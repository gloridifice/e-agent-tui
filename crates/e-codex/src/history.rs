use e_runtime::{
    agent::{TimelineFact, TimelineRecord},
    RuntimeError,
};
use serde_json::json;

use crate::{
    protocol::{self, Page, Turn, TurnStatus},
    wire::{decode_value, fault, Wire},
};

const MAX_HISTORY_BYTES: usize = 512 * 1024;
const MAX_PAGES: usize = 4;
const PAGE_LIMIT: usize = 8;

/// Finalized projection of the current native branch; not a continuation or a handoff.
pub(crate) async fn snapshot(
    wire: &mut Wire,
    thread: &str,
) -> Result<(Vec<TimelineRecord>, bool), RuntimeError> {
    let mut cursor = None;
    let mut seen_cursors = std::collections::HashSet::new();
    let mut seen_turns = std::collections::HashSet::new();
    let mut turns = Vec::new();
    let mut bytes = 0;
    let mut incomplete = false;
    'pages: for _ in 0..MAX_PAGES {
        let page: Page<Turn> = decode_value(wire.exchange("thread/turns/list", json!({
            "threadId":thread, "cursor":cursor, "limit":PAGE_LIMIT, "sortDirection":"desc", "itemsView":"full"
        })).await?)?;
        if page.data.len() > PAGE_LIMIT {
            return Err(fault("Codex history exceeded the requested page limit"));
        }
        cursor = page.next_cursor;
        for turn in page.data {
            if !seen_turns.insert(turn.id.clone()) {
                return Err(fault("Codex history repeated a native turn"));
            }
            if turn.status == TurnStatus::InProgress
                || turn
                    .items_view
                    .as_deref()
                    .is_some_and(|view| view != "full")
            {
                incomplete = true;
                continue;
            }
            let size = serde_json::to_vec(&turn.items)
                .map_err(|_| fault("Invalid Codex history items"))?
                .len();
            if bytes + size > MAX_HISTORY_BYTES {
                incomplete = true;
                break 'pages;
            }
            bytes += size;
            turns.push(turn);
        }
        let Some(next) = &cursor else { break };
        if !seen_cursors.insert(next.clone()) {
            return Err(fault("Codex history repeated its pagination cursor"));
        }
    }
    let mut facts = Vec::new();
    for turn in turns.into_iter().rev() {
        facts.push(TimelineFact::TurnStart);
        for item in turn.items {
            if let Some(fact) = protocol::item_fact(&item) {
                facts.push(fact);
            } else if let Some(id) = item.get("id").and_then(serde_json::Value::as_str) {
                let scoped_id = format!("{}:{id}", turn.id);
                if let Some(mut result) = protocol::tool_result(&item, scoped_id.clone(), "", false)
                {
                    // Historical output and argument payloads are not part of the display snapshot.
                    if let TimelineFact::ToolResult {
                        output,
                        output_truncated,
                        ..
                    } = &mut result
                    {
                        *output_truncated |= !output.is_empty();
                        output.clear();
                    }
                    if let Some(call) = protocol::tool_call(&item, scoped_id) {
                        facts.extend([call, result]);
                    }
                }
            }
        }
        facts.push(TimelineFact::TurnEnd {
            reason: Some(turn.status.label().into()),
            error_message: None,
            error_code: None,
        });
    }
    Ok((
        facts.into_iter().map(record).collect(),
        incomplete || cursor.is_some(),
    ))
}

pub(crate) fn record(fact: TimelineFact) -> TimelineRecord {
    TimelineRecord {
        sequence: None,
        time_ms: None,
        surface: None,
        source_sequences: Vec::new(),
        fact,
    }
}
