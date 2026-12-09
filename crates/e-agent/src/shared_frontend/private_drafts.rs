use std::{
    collections::HashMap,
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{bail, Context};
use e_agent::storage::{ensure_private_directory, ConversationId, MAX_SAVED_COMPOSER_BYTES};
use e_tui::input::{InputState, SavedComposer};
use sha2::{Digest, Sha256};

pub(super) const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(350);

pub(super) struct Drafts {
    directory: PathBuf,
    _lease: File,
    saved: HashMap<ConversationId, Checkpoint>,
}

enum Checkpoint {
    Baseline([u8; 32]),
    PendingSeed,
    // Leave the original intact rather than replacing it or falling back to the seed.
    Unreadable,
}

#[derive(serde::Deserialize)]
struct LegacySeed {
    composer: SavedComposer,
}

pub(super) fn restore_legacy(
    input: &mut InputState,
    id: &ConversationId,
    legacy: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(raw) = legacy {
        let seed = serde_json::from_str::<LegacySeed>(raw)
            .map_err(|_| anyhow::anyhow!("Invalid legacy composer checkpoint"))?;
        input
            .restore_composer(seed.composer, id.as_str())
            .map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

impl Drafts {
    pub(super) fn from_env(root: &Path) -> anyhow::Result<Option<Self>> {
        let Some(identity) = env::var_os("EAGENT_DRAFT_CLIENT") else {
            return Ok(None);
        };
        let identity = identity.to_str().context("Invalid EAGENT_DRAFT_CLIENT")?;
        Self::open(root, identity).map(Some)
    }

    fn open(root: &Path, identity: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (1..=64).contains(&identity.len())
                && identity
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')),
            "EAGENT_DRAFT_CLIENT must be 1–64 lowercase letters, digits, underscores or hyphens"
        );
        let parent = root.join("private-drafts");
        ensure_private_directory(&parent)?;
        let directory = parent.join(format!("client-{identity}"));
        ensure_private_directory(&directory)?;
        let path = directory.join(".lease");
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lease = match options.open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                regular_file(&path)?;
                OpenOptions::new().read(true).write(true).open(&path)?
            }
            Err(error) => return Err(error.into()),
        };
        match lease.try_lock() {
            Ok(()) => (),
            Err(fs::TryLockError::WouldBlock) => bail!("EAGENT_DRAFT_CLIENT is already in use"),
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        Ok(Self {
            directory,
            _lease: lease,
            saved: HashMap::new(),
        })
    }

    fn path(&self, id: &ConversationId) -> PathBuf {
        self.directory.join(format!("{id}.json", id = id.as_str()))
    }

    pub(super) fn restore(
        &mut self,
        input: &mut InputState,
        id: &ConversationId,
        legacy: Option<&str>,
    ) -> anyhow::Result<()> {
        let result = (|| {
            let path = self.path(id);
            match regular_file(&path) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let baseline = if legacy.is_some() {
                        Checkpoint::PendingSeed
                    } else {
                        Checkpoint::Baseline(Sha256::digest(encode(input, id)?).into())
                    };
                    self.saved.insert(id.clone(), baseline);
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            }
            let mut bytes = Vec::new();
            File::open(path)?
                .take(MAX_SAVED_COMPOSER_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(
                bytes.len() <= MAX_SAVED_COMPOSER_BYTES,
                "Private composer exceeds its storage limit"
            );
            let composer = serde_json::from_slice(&bytes)
                .map_err(|_| anyhow::anyhow!("Invalid private composer checkpoint"))?;
            input
                .restore_composer(composer, id.as_str())
                .map_err(anyhow::Error::msg)?;
            self.saved.insert(
                id.clone(),
                Checkpoint::Baseline(Sha256::digest(encode(input, id)?).into()),
            );
            Ok(true)
        })();
        match result {
            Ok(true) => Ok(()),
            Ok(false) => restore_legacy(input, id, legacy),
            Err(error) => {
                self.saved.insert(id.clone(), Checkpoint::Unreadable);
                Err(error)
            }
        }
    }

    pub(super) fn checkpoint(
        &mut self,
        id: &ConversationId,
        composer: Result<SavedComposer, &'static str>,
    ) -> anyhow::Result<()> {
        let path = self.path(id);
        let Some(last @ (Checkpoint::Baseline(_) | Checkpoint::PendingSeed)) =
            self.saved.get_mut(id)
        else {
            return Ok(());
        };
        let bytes = encode_saved(composer)?;
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        if matches!(last, Checkpoint::Baseline(previous) if *previous == digest) {
            return Ok(());
        }
        let mut file = tempfile::NamedTempFile::new_in(&self.directory)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        *last = Checkpoint::Baseline(digest);
        Ok(())
    }
}

fn encode(input: &InputState, id: &ConversationId) -> anyhow::Result<Vec<u8>> {
    encode_saved(input.saved_composer(id.as_str()))
}

fn encode_saved(composer: Result<SavedComposer, &'static str>) -> anyhow::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&composer.map_err(anyhow::Error::msg)?)?;
    anyhow::ensure!(
        bytes.len() <= MAX_SAVED_COMPOSER_BYTES,
        "Private composer exceeds its storage limit"
    );
    Ok(bytes)
}

fn regular_file(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let safe = {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    };
    #[cfg(unix)]
    let safe = {
        use std::os::unix::fs::MetadataExt;
        meta.mode() & 0o077 == 0 && meta.nlink() == 1
    };
    #[cfg(not(any(unix, windows)))]
    let safe = false;
    if !meta.is_file() || !safe {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Unsafe private draft file",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use e_agent::storage::resolve_state_root;

    #[test]
    fn private_drafts_restore_by_scope_and_conversation_without_reseeding_a_clear(
    ) -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = resolve_state_root(Some(temp.path().join("state")))?;
        let first = ConversationId::random()?;
        let second = ConversationId::random()?;
        let legacy =
            r#"{"composer":{"text":"legacy seed","cursor":11,"multiline":false,"files":[]}}"#;
        let mut owner = Drafts::open(&root, "terminal-a")?;
        assert!(Drafts::open(&root, "terminal-a").is_err());
        let config = e_tui::Config::default();
        let mut a = InputState::new(&config);
        owner.restore(&mut a, &first, Some(legacy))?;
        assert_eq!(a.buf, "legacy seed");
        a.restore_text(String::new());
        owner.checkpoint(&first, a.saved_composer(first.as_str()))?;
        owner.restore(&mut a, &second, None)?;
        a.restore_text("newer private draft".into());
        owner.checkpoint(&second, a.saved_composer(second.as_str()))?;
        drop(owner);

        let mut reopened = Drafts::open(&root, "terminal-a")?;
        let mut a = InputState::new(&config);
        reopened.restore(&mut a, &first, Some(legacy))?;
        assert!(a.buf.is_empty());
        reopened.restore(&mut a, &second, Some(legacy))?;
        assert_eq!(a.buf, "newer private draft");
        let mut other = Drafts::open(&root, "terminal-b")?;
        let mut b = InputState::new(&config);
        other.restore(&mut b, &second, None)?;
        assert!(b.buf.is_empty());
        Ok(())
    }
}
