//! Width- and materialization-dependent frontend state.

use std::{collections::HashMap, time::Instant};

use ratatui::style::Color;

use crate::{
    cache::TranscriptRenderCache, display::DisplayId, reveal::RevealTrack,
    transcript_layout::MarkdownLayoutRegistry,
};

mod status_flash;

#[derive(Debug, Clone)]
pub struct ActivityTransition {
    pub done_since: Instant,
    pub from: Color,
}

/// Domain transcript text remains exclusively in `TimelineModel`; this owner
/// keeps caches, provenance indexes, animation state, and stable unit allocators.
pub struct RenderState {
    pub markdown_layout: MarkdownLayoutRegistry,
    pub activity_transitions: HashMap<DisplayId, ActivityTransition>,
    pub next_unit: u64,
    pub units: HashMap<u64, String>,
    pub transcript_cache: TranscriptRenderCache,
    /// Live assistant Markdown paint cursors. Semantic source remains in the
    /// transcript; replay/history never create these sidecars.
    pub transcript_reveals: HashMap<DisplayId, RevealTrack>,
    pub activity_frame: usize,
    pub(crate) retry_frame: usize,
    pub(crate) status_flashes: status_flash::StatusFlashes,
    pub(crate) tips: crate::tips::TipRotation,
    pub(crate) selection_layout: crate::selection_layout::SelectionLayout,
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            markdown_layout: MarkdownLayoutRegistry::default(),
            activity_transitions: HashMap::new(),
            next_unit: 0,
            units: HashMap::new(),
            transcript_cache: TranscriptRenderCache {
                width: 80,
                ..TranscriptRenderCache::default()
            },
            transcript_reveals: HashMap::new(),
            activity_frame: 0,
            retry_frame: 0,
            status_flashes: status_flash::StatusFlashes::default(),
            tips: crate::tips::TipRotation::default(),
            selection_layout: Default::default(),
        }
    }
}
