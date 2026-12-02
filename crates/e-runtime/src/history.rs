use crate::BackendId;

/// Export the latest finalized portion of the attached branch, not UI history.
#[derive(Debug, Clone, Copy)]
pub struct HistoryExportRequest {
    pub max_turns: usize,
    pub max_items: usize,
    pub max_text_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct HistoryExport {
    pub backend: BackendId,
    pub source_id: String,
    /// Newest native turn observed, even if omitted from the export.
    pub head_turn: Option<String>,
    /// Chronological, whole entries in the retained range.
    pub items: Vec<HistoryItem>,
    pub omissions: Vec<HistoryOmission>,
}

#[derive(Debug, Clone)]
pub struct HistoryItem {
    pub turn_id: String,
    pub item_id: String,
    pub content: HistoryContent,
}

#[derive(Debug, Clone)]
pub enum HistoryContent {
    User(String),
    Assistant(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryOmission {
    Limit,
    UnfinishedOrPartialTurn,
    NonTextOrPrivateItem,
}
