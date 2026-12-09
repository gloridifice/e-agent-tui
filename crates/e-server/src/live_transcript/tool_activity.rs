use std::collections::HashMap;

use e_runtime::{
    agent::{ActivityState, TimelineFact, ToolActivity, ToolReference},
    tool_data::{literal_tool_text, ToolPreviewPrimary},
};

use crate::storage::{RecordContent, RunId};

#[derive(Default)]
pub(super) struct Activities {
    run: Option<RunId>,
    calls: HashMap<String, (&'static str, String)>,
}

impl Activities {
    pub(super) fn observe(
        &mut self,
        run: Option<&RunId>,
        fact: &TimelineFact,
    ) -> Option<RecordContent> {
        if self.run.as_ref() != run {
            self.calls.clear();
            self.run = run.cloned();
        }
        run?;
        match fact {
            TimelineFact::ToolCall(call) if call.id.len() <= 256 => {
                if self.calls.len() < 256 || self.calls.contains_key(&call.id) {
                    if let Some(operand) = display_operand(call) {
                        self.calls.insert(call.id.clone(), operand);
                    }
                }
                None
            }
            TimelineFact::ToolResult {
                activity_id, state, ..
            } => {
                let outcome = match state {
                    ActivityState::Success => "Completed",
                    ActivityState::Failure => "Failed",
                    ActivityState::Cancelled => "Cancelled",
                    _ => return None,
                };
                let (tool, operand) = self.calls.remove(activity_id)?;
                Some(RecordContent::ToolSummary {
                    tool: tool.into(),
                    summary: format!("{operand} · {outcome}"),
                })
            }
            _ => None,
        }
    }
}

fn display_operand(call: &ToolActivity) -> Option<(&'static str, String)> {
    let candidate = match call.preview.as_ref().map(|p| &p.primary) {
        Some(
            primary @ (ToolPreviewPrimary::Command { .. }
            | ToolPreviewPrimary::Locations { .. }
            | ToolPreviewPrimary::Location { .. }
            | ToolPreviewPrimary::Search { .. }
            | ToolPreviewPrimary::Named { .. }),
        ) => {
            let label = match primary {
                ToolPreviewPrimary::Command { .. } => "Command",
                ToolPreviewPrimary::Search { .. } => "Search",
                ToolPreviewPrimary::Named { .. } => "Tool",
                _ => "File",
            };
            (label, primary.activity_operand()?)
        }
        _ => match call.reference.as_ref()? {
            ToolReference::Command { command } => ("Command", command.lines().next()?.to_owned()),
            ToolReference::Path { path }
            | ToolReference::Lines { path, .. }
            | ToolReference::Diff {
                path: Some(path), ..
            } => ("File", path.clone()),
            ToolReference::SearchResult { query, .. } => ("Search", query.clone()),
            _ => return None,
        },
    };
    let lower = candidate.1.to_ascii_lowercase();
    if [
        "authorization",
        "bearer ",
        "password",
        "passwd",
        "secret",
        "token",
        "api_key",
        "api-key",
        "apikey",
        "private key",
        "sk-",
        "ghp_",
        "xoxb-",
        "://",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        return None;
    }
    Some((candidate.0, literal_tool_text(&candidate.1, 512, false)?))
}
