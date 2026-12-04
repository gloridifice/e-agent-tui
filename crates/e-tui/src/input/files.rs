use std::{
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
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
    reference: PasteRef,
}

impl FileChip {
    pub(super) fn label(&self, language: Language) -> String {
        tr_args(
            language,
            "composer.file_ready",
            &[
                ("bytes", self.bytes.to_string()),
                ("name", format!("{}.txt", self.reference.artifact)),
            ],
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct DraftFiles {
    pub(super) chips: Vec<Span<FileChip>>,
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
            let reference = &chip.value.reference;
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
                    reference: PasteRef {
                        conversation: owner.into(),
                        artifact: file.artifact,
                    },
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

    pub(crate) fn paste_composer(&mut self, raw: String, threshold: usize) {
        let to_file = threshold != 0
            && raw.len() > threshold
            && self.search.is_none()
            && self.ordinary_file_draft()
            && {
                let at = char_to_byte(&self.buf, self.cursor);
                ordinary(&format!("{}{raw}{}", &self.buf[..at], &self.buf[at..]))
            };
        if to_file {
            self.temp_paste = Some(raw);
        } else {
            self.paste(&normalize_paste_text(&raw));
        }
    }

    pub(crate) fn ordinary_file_draft(&self) -> bool {
        ordinary(&self.buf)
    }

    pub(crate) fn paste_preview(&self) -> Option<(PasteChipId, PasteRef)> {
        let span = self
            .files
            .chips
            .iter()
            .find(|span| span.end() == self.cursor)
            .or_else(|| {
                self.files
                    .chips
                    .iter()
                    .find(|span| span.start() == self.cursor)
            })?;
        Some((span.value.id, span.value.reference.clone()))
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
        self.ordinary_file_draft()
            && submission.chips.len() == self.files.chips.len()
            && submission.chips.iter().all(|(id, reference)| {
                self.files
                    .chips
                    .iter()
                    .any(|span| span.value.id == *id && span.value.reference == *reference)
            })
    }

    pub(super) fn file_submission(&self) -> super::InputAction {
        super::InputAction::FileDraft(if self.ordinary_file_draft() {
            let mut spans: Vec<_> = self.files.chips.iter().collect();
            spans.sort_by_key(|span| span.start());
            let chips = spans
                .into_iter()
                .map(|span| (span.value.id, span.value.reference.clone()))
                .collect();
            Ok(PasteSubmission { chips })
        } else {
            Err(crate::i18n::tr(
                self.language,
                "composer.file_ordinary_only",
            ))
        })
    }
}
