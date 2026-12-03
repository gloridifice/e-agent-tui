#![forbid(unsafe_code)]

//! Owned native-agent contracts and bounded runtime channels.

pub mod action;
pub mod agent;
pub mod delegation_guidance;
pub mod lifecycle;
pub mod link;
pub mod mcp;
pub mod resume;
pub mod side;
pub mod tool_data;

pub use action::{AgentRequest, PromptImage, PromptInput, PromptPart, QuestionAnswer};
pub use agent::AgentEvent;
mod approval;
mod history;

pub use approval::*;
pub use history::*;
pub use lifecycle::*;

use serde::{Deserialize, Serialize};

/// User-wide route stored separately from frontend presentation settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CompactionModel {
    pub version: u32,
    pub provider: String,
    pub model: String,
}

impl CompactionModel {
    pub fn is_valid(&self) -> bool {
        self.version == 1 && !self.provider.trim().is_empty() && !self.model.trim().is_empty()
    }
}
