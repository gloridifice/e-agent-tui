use std::{
    ops::Range,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

use super::{char_to_byte, normalize_paste_text, AtomicBlockRange, InputState, IMAGE_MARKER};
use crate::i18n::{tr_args, Language};

/// Process-local identity of an atomic composer block. It is never reused by a
/// replacement draft or pane, and never goes into the native prompt protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteChipId(u64);

impl PasteChipId {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("paste identities exhausted"),
        )
    }

    pub(crate) fn preview_key(self) -> crate::PreviewKey {
        crate::PreviewKey(format!("draft-paste:{}", self.0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteRef {
    pub conversation: String,
    pub artifact: String,
}

#[derive(Clone)]
pub struct PasteWrite {
    pub chip: PasteChipId,
    pub retry: Option<PasteRef>,
    pub text: Arc<str>,
}

impl std::fmt::Debug for PasteWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasteWrite")
            .field("chip", &self.chip)
            .field("bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub enum PastePublication {
    Ready(PasteRef),
    Failed {
        reference: Option<PasteRef>,
        error: String,
    },
}

#[derive(Clone)]
pub(super) struct Span<T> {
    pub(super) range: Range<usize>,
    pub(super) value: T,
}

impl<T> AtomicBlockRange for Span<T> {
    fn start(&self) -> usize {
        self.range.start
    }
    fn end(&self) -> usize {
        self.range.end
    }
    fn shift(&mut self, delta: isize) {
        self.range.start = self.range.start.saturating_add_signed(delta);
        self.range.end = self.range.end.saturating_add_signed(delta);
    }
}

#[derive(Clone)]
pub(super) struct FileChip {
    pub(super) id: PasteChipId,
    bytes: usize,
    pub(super) state: ChipState,
}

#[derive(Clone)]
pub(super) enum ChipState {
    Pending(Arc<str>),
    Ready(PasteRef),
    Failed {
        source: Arc<str>,
        reference: Option<PasteRef>,
        error: String,
    },
}

impl FileChip {
    pub(super) fn label(&self, language: Language) -> String {
        let (key, name) = match &self.state {
            ChipState::Pending(_) => ("composer.file_pending", "".into()),
            ChipState::Ready(reference) => {
                ("composer.file_ready", format!("{}.txt", reference.artifact))
            }
            ChipState::Failed { .. } => ("composer.file_failed", "".into()),
        };
        tr_args(
            language,
            key,
            &[("bytes", self.bytes.to_string()), ("name", name)],
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct DraftFiles {
    pub(super) chips: Vec<Span<FileChip>>,
    pub(super) pastes: Vec<Span<PasteOrigin>>,
}

#[derive(Clone)]
pub(super) enum PasteOrigin {
    Text(Option<Arc<str>>),
    ImagePath,
}

pub(crate) enum PastePreview {
    Ready(PasteChipId, PasteRef),
    Failed(PasteChipId, Arc<str>),
    Pending,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteSubmission {
    pub chips: Vec<(PasteChipId, PasteRef)>,
}

fn ordinary(text: &str) -> bool {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == IMAGE_MARKER);
    let text = crate::model_marks::prefix(text).map_or(text, |(_, end)| text[end..].trim_start());
    !text.starts_with(['!', '/'])
}

pub(crate) fn paste_preview_text(text: &str) -> String {
    normalize_paste_text(text)
        .chars()
        .map(|c| {
            if c.is_control() && !matches!(c, '\n' | '\t') {
                '�'
            } else {
                c
            }
        })
        .collect()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SavedComposer {
    pub text: String,
    cursor: usize,
    multiline: bool,
    files: Vec<SavedFile>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedFile {
    position: usize,
    artifact: String,
    bytes: usize,
}

impl InputState {
    pub fn saved_composer(&self, owner: &str) -> Result<SavedComposer, &'static str> {
        if !self.image_blocks.is_empty() {
            return Err("Image drafts cannot be saved");
        }
        let mut files = Vec::new();
        for chip in &self.files.chips {
            let ChipState::Ready(reference) = &chip.value.state else {
                return Err("Finish saving or remove pending text files before quitting");
            };
            if reference.conversation != owner {
                return Err("Composer file belongs to another conversation");
            }
            files.push(SavedFile {
                position: chip.range.start,
                artifact: reference.artifact.clone(),
                bytes: chip.value.bytes,
            });
        }
        Ok(SavedComposer {
            text: self.buf.clone(),
            cursor: self.cursor,
            multiline: self.multiline,
            files,
        })
    }

    pub fn restore_composer(
        &mut self,
        saved: SavedComposer,
        owner: &str,
    ) -> Result<(), &'static str> {
        let count = saved.text.chars().count();
        let mut chips = Vec::new();
        for file in saved.files {
            if file.position >= count
                || saved.text.chars().nth(file.position) != Some(IMAGE_MARKER)
                || chips
                    .iter()
                    .any(|chip: &Span<FileChip>| chip.range.start == file.position)
            {
                return Err("Invalid saved composer file position");
            }
            chips.push(Span {
                range: file.position..file.position + 1,
                value: FileChip {
                    id: PasteChipId::next(),
                    bytes: file.bytes,
                    state: ChipState::Ready(PasteRef {
                        conversation: owner.into(),
                        artifact: file.artifact,
                    }),
                },
            });
        }
        self.restore_text(saved.text);
        self.cursor = saved.cursor.min(count);
        self.multiline = saved.multiline;
        self.files.chips = chips;
        Ok(())
    }

    pub fn composer_matches(&self, prompt: &crate::PromptInput) -> bool {
        self.files.chips.is_empty() && self.prompt() == *prompt
    }

    pub(crate) fn paste_composer(&mut self, raw: &str, threshold: usize) {
        let eligible = !raw.is_empty() && self.search.is_none() && self.ordinary_file_draft() && {
            let at = char_to_byte(&self.buf, self.cursor);
            ordinary(&format!("{}{raw}{}", &self.buf[..at], &self.buf[at..]))
        };
        if eligible && threshold != 0 && raw.len() > threshold {
            self.insert_file(Arc::from(raw));
        } else {
            let normalized = normalize_paste_text(raw);
            let start = self.cursor;
            self.paste(&normalized);
            if eligible {
                self.files.pastes.push(Span {
                    range: start..self.cursor,
                    value: PasteOrigin::Text((normalized != raw).then(|| Arc::from(raw))),
                });
            }
        }
    }

    pub(crate) fn paste_image_path(&mut self, path: &str) {
        let start = self.cursor;
        self.paste(path);
        if start != self.cursor {
            self.files.pastes.push(Span {
                range: start..self.cursor,
                value: PasteOrigin::ImagePath,
            });
        }
    }

    pub(crate) fn ordinary_file_draft(&self) -> bool {
        ordinary(&self.buf)
    }

    fn insert_file(&mut self, text: Arc<str>) {
        let start = self.cursor;
        self.shift_blocks_for_insert(start, 1);
        self.buf
            .insert(char_to_byte(&self.buf, start), IMAGE_MARKER);
        self.cursor += 1;
        self.suggest = None;
        self.command_completion = None;
        let id = PasteChipId::next();
        self.files.chips.push(Span {
            range: start..self.cursor,
            value: FileChip {
                id,
                bytes: text.len(),
                state: ChipState::Pending(text.clone()),
            },
        });
        self.paste_write = Some(PasteWrite {
            chip: id,
            retry: None,
            text,
        });
    }

    pub(crate) fn convert_paste_at_cursor(&mut self) -> Result<(), &'static str> {
        if !self.ordinary_file_draft() || self.search.is_some() || self.suggest.is_some() {
            return Err("composer.file_ordinary_only");
        }
        let count = self.buf.chars().count();
        let at = if self.cursor == 0 { 0 } else { self.cursor - 1 };
        if let Some(chip) = self.files.chips.iter_mut().find(|c| c.range.contains(&at)) {
            let ChipState::Failed {
                source, reference, ..
            } = &chip.value.state
            else {
                return Err("composer.file_already_selected");
            };
            self.paste_write = Some(PasteWrite {
                chip: chip.value.id,
                retry: reference.clone(),
                text: source.clone(),
            });
            chip.value.state = ChipState::Pending(source.clone());
            return Ok(());
        }
        let (range, exact) = if let Some(paste) = self
            .files
            .pastes
            .iter()
            .find(|span| span.range.contains(&at))
        {
            match &paste.value {
                PasteOrigin::Text(exact) => (paste.range.clone(), exact.clone()),
                PasteOrigin::ImagePath => return Err("composer.file_no_text"),
            }
        } else if let Some((start, end)) = self.block_ranges().find(|(s, e)| (*s..*e).contains(&at))
        {
            if self.image_blocks.iter().any(|b| b.start == start) {
                return Err("composer.file_no_text");
            }
            (start..end, None)
        } else {
            let mut range = 0..count;
            let spans = self
                .block_ranges()
                .chain(self.files.pastes.iter().map(|p| (p.start(), p.end())));
            for (start, end) in spans {
                if end <= at {
                    range.start = range.start.max(end);
                }
                if start > at {
                    range.end = range.end.min(start);
                }
            }
            (range, None)
        };
        let text = exact.unwrap_or_else(|| {
            Arc::from(
                &self.buf[char_to_byte(&self.buf, range.start)..char_to_byte(&self.buf, range.end)],
            )
        });
        if text.trim().is_empty() {
            return Err("composer.file_no_text");
        }
        self.remove_range(range.start, range.end);
        self.insert_file(text);
        Ok(())
    }

    pub(crate) fn paste_preview(&self) -> Option<PastePreview> {
        let (range, chip) = self
            .files
            .chips
            .iter()
            .find(|span| span.end() == self.cursor)
            .or_else(|| {
                self.files
                    .chips
                    .iter()
                    .find(|span| span.start() == self.cursor)
            })
            .map(|span| (&span.range, &span.value))?;
        debug_assert_eq!(range.len(), 1);
        Some(match &chip.state {
            ChipState::Ready(reference) => PastePreview::Ready(chip.id, reference.clone()),
            ChipState::Failed { source, .. } => PastePreview::Failed(chip.id, source.clone()),
            ChipState::Pending(_) => PastePreview::Pending,
        })
    }

    /// Pending publication can still refer to a just-detached conversation.
    pub fn paste_conversation_ids(&self) -> Option<Vec<String>> {
        let mut conversations = Vec::new();
        for chip in self.files.chips.iter().chain(&self.saved_files.chips) {
            match &chip.value.state {
                ChipState::Pending(_) => return None,
                ChipState::Ready(reference)
                | ChipState::Failed {
                    reference: Some(reference),
                    ..
                } => {
                    conversations.push(reference.conversation.clone());
                }
                ChipState::Failed {
                    reference: None, ..
                } => {}
            }
        }
        Some(conversations)
    }

    pub(crate) fn has_paste_chip(&self, id: PasteChipId) -> bool {
        self.files.chips.iter().any(|span| span.value.id == id)
    }

    pub(crate) fn has_paste_preview(&self, key: &crate::PreviewKey) -> bool {
        self.files
            .chips
            .iter()
            .any(|span| &span.value.id.preview_key() == key)
    }

    pub fn resolve_paste_submission(
        &self,
        submission: &PasteSubmission,
        paths: Vec<String>,
    ) -> Option<crate::PromptInput> {
        if paths.len() != submission.chips.len() || !self.owns_paste_submission(submission) {
            return None;
        }
        let replacements = submission
            .chips
            .iter()
            .zip(paths)
            .map(|((id, _), path)| {
                let position = self
                    .files
                    .chips
                    .iter()
                    .find(|span| span.value.id == *id)
                    .expect("verified chip")
                    .start();
                if self.buf[..char_to_byte(&self.buf, position)].ends_with('@') {
                    return None;
                }
                Some((position, position + 1, e_runtime::PromptPart::Text(path)))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(self.prompt_with_parts(replacements.into_iter()))
    }

    pub(crate) fn owns_paste_submission(&self, submission: &PasteSubmission) -> bool {
        self.ordinary_file_draft() && submission.chips.len() == self.files.chips.len()
            && submission.chips.iter().all(|(id, reference)| self.files.chips.iter().any(|span| {
                span.value.id == *id && matches!(&span.value.state, ChipState::Ready(current) if current == reference)
            }))
    }

    pub(crate) fn complete_paste(
        &mut self,
        id: PasteChipId,
        publication: PastePublication,
    ) -> bool {
        self.files
            .chips
            .iter_mut()
            .chain(&mut self.saved_files.chips)
            .find(|span| span.value.id == id)
            .is_some_and(|span| {
                let ChipState::Pending(source) = &span.value.state else {
                    return false;
                };
                span.value.state = match publication {
                    PastePublication::Ready(reference) => ChipState::Ready(reference),
                    PastePublication::Failed { reference, error } => ChipState::Failed {
                        source: source.clone(),
                        reference,
                        error,
                    },
                };
                true
            })
    }

    pub(super) fn file_submission(&self) -> super::InputAction {
        let mut spans: Vec<_> = self.files.chips.iter().collect();
        spans.sort_by_key(|span| span.start());
        let chips = spans
            .into_iter()
            .map(|span| match &span.value.state {
                ChipState::Ready(reference) => Ok((span.value.id, reference.clone())),
                ChipState::Pending(_) => Err(crate::i18n::tr(self.language, "composer.file_wait")),
                ChipState::Failed { error, .. } => Err(tr_args(
                    self.language,
                    "composer.file_write_error",
                    &[("error", error.clone())],
                )),
            })
            .collect::<Result<Vec<_>, _>>();
        super::InputAction::FileDraft(if self.ordinary_file_draft() {
            chips.map(|chips| PasteSubmission { chips })
        } else {
            Err(crate::i18n::tr(
                self.language,
                "composer.file_ordinary_only",
            ))
        })
    }
}
