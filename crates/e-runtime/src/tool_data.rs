//! Structured tool observations; no terminal or layout state.

/// A 1-based inclusive line window. `end: None` is open-ended (through EOF).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LineSelection {
    pub start: usize,
    pub end: Option<usize>,
}

/// Settled command metrics: retained line count, truncation qualification, and
/// wall-clock duration in milliseconds (None while still running or unknown).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ToolMetrics {
    pub output_lines: usize,
    pub truncated: bool,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ToolPreviewPrimary {
    Location {
        path: String,
        lines: Option<LineSelection>,
    },
    Command {
        command: String,
        metrics: ToolMetrics,
    },
    Search {
        query: String,
        path: Option<String>,
    },
    Json {
        source: String,
        truncated: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ToolPreviewSecondary {
    Terminal { output: String, truncated: bool },
}

/// Provider-neutral structured tool preview. Semantic content only: no Ratatui
/// styles, no terminal-width wrapping, and no DSH-specific field names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ToolPreview {
    pub name: String,
    pub primary: ToolPreviewPrimary,
    pub secondary: Option<ToolPreviewSecondary>,
}

/// Event-authored unified mutation text. The optional path is a syntax hint;
/// `source` remains unchanged so adapters never need to parse or recompute it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MutationDiff {
    pub path: Option<String>,
    pub source: String,
}

/// One event-supplied mutation fragment. `old`/`new` are the raw before/after
/// texts; `anchor_line` records an insert's 0-based insertion line when the
/// event supplied no before-image.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MutationHunk {
    pub path: Option<String>,
    pub old: Option<String>,
    pub new: Option<String>,
    pub anchor_line: Option<usize>,
}
