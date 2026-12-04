use e_agent::storage::{ArtifactId, Conversation, Error, Result as StorageResult};
use e_tui::{
    action::PasteEffect,
    input::{PasteRef, PasteSubmission},
    EffectResult,
};
use std::io::Write;
use tokio::task::JoinSet;

pub(crate) async fn save_temp_paste(text: String) -> Result<String, String> {
    const MAX_TEMP_PASTE_BYTES: usize = 8 * 1024 * 1024;
    if text.len() > MAX_TEMP_PASTE_BYTES {
        return Err("Paste exceeds 8 MiB".into());
    }
    tokio::task::spawn_blocking(move || {
        let dir = std::path::absolute(std::env::temp_dir()).map_err(|error| error.to_string())?;
        let mut file = tempfile::Builder::new()
            .prefix("e-paste-")
            .suffix(".txt")
            .tempfile_in(dir)
            .map_err(|error| error.to_string())?;
        let path = file
            .path()
            .to_str()
            .filter(|path| !path.chars().any(char::is_control))
            .ok_or_else(|| "Temporary file path cannot be represented as text".to_owned())?;
        // A leading slash in an unquoted Unix path would route to a command.
        #[cfg(unix)]
        let path = path.replace('\\', "\\\\");
        let path = format!("\"{}\"", path.replace('"', "\\\""));
        file.write_all(text.as_bytes())
            .map_err(|error| error.to_string())?;
        file.keep().map_err(|error| error.error.to_string())?;
        Ok(path)
    })
    .await
    .map_err(|error| error.to_string())?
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

fn artifact(owner: &Conversation, reference: &PasteRef) -> StorageResult<ArtifactId> {
    if owner.id().as_str() != reference.conversation {
        return Err(Error::Conflict(
            "file is not owned by the open conversation",
        ));
    }
    ArtifactId::parse(&reference.artifact)
}

async fn read(owner: &Conversation, reference: PasteRef) -> StorageResult<String> {
    owner.read_artifact(artifact(owner, &reference)?).await
}

async fn check(owner: &Conversation, submission: &PasteSubmission) -> StorageResult<()> {
    resolve(owner, submission).await.map(|_| ())
}

pub(crate) async fn resolve(
    owner: &Conversation,
    submission: &PasteSubmission,
) -> StorageResult<(Vec<ArtifactId>, Vec<String>)> {
    if submission.chips.len() > e_agent::storage::MAX_RECORD_ARTIFACTS {
        return Err(Error::Limit("input has too many paste references"));
    }
    let ids = submission
        .chips
        .iter()
        .map(|(_, reference)| artifact(owner, reference))
        .collect::<StorageResult<Vec<_>>>()?;
    let paths = owner.paste_paths(ids.clone()).await?;
    Ok((ids, paths))
}
