//! Tool and Code Mode parsing helpers.

use serde_json::Value;

pub(super) fn string(data: &Value, key: &str, fallback: &str) -> String {
    data.get(key)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_owned()
}

pub(super) fn parse(event_type: &str, data: &Value) -> super::HostEventKind {
    use super::{
        content::{content_text, parse_content},
        HostEventKind,
    };
    match event_type {
        "tool/call" => HostEventKind::ToolCall {
            call_id: string(data, "callId", ""),
            name: string(data, "name", "tool"),
            arguments: string(data, "arguments", ""),
        },
        "tool/result" => {
            let result = data
                .get("message")
                .and_then(|message| message.get("content"))
                .and_then(Value::as_array)
                .and_then(|blocks| blocks.first());
            HostEventKind::ToolResult {
                call_id: result
                    .and_then(|block| block.get("toolCallId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                output: content_text(
                    &parse_content(result.and_then(|block| block.get("content"))),
                    false,
                ),
                is_error: data.get("error").is_some()
                    || result
                        .and_then(|block| block.get("isError"))
                        .and_then(Value::as_bool)
                        == Some(true),
                output_truncated: data.get("dshTuiOutputTrimmed").and_then(Value::as_bool)
                    == Some(true),
                mutation_hunks: parse_mutation_hunks(data),
            }
        }
        "tool/code-dispatch-start" => HostEventKind::CodeDispatchStart {
            root_call_id: string(data, "rootCallId", ""),
            parent_call_id: string(data, "parentCallId", ""),
            sub_call_id: string(data, "subCallId", ""),
            name: string(data, "name", "tool"),
            arguments: dispatch_arguments(data),
        },
        "tool/code-dispatch" => HostEventKind::CodeDispatchEnd {
            sub_call_id: string(data, "subCallId", ""),
            is_error: data
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            name: data.get("name").and_then(Value::as_str).map(str::to_owned),
            arguments: dispatch_arguments(data),
            output: content_text(&parse_content(data.get("content")), false),
            output_truncated: data["dshTuiTrimmed"] == true,
        },
        _ => unreachable!("tool parser called for {event_type}"),
    }
}

fn dispatch_arguments(data: &Value) -> String {
    match data.get("arguments") {
        Some(Value::String(arguments)) => arguments.clone(),
        Some(arguments @ Value::Object(_)) => arguments.to_string(),
        _ => String::new(),
    }
}

/// Narrow `data.meta.diffs` into ordered mutation hunks or path-only targets.
fn parse_mutation_hunks(data: &Value) -> Vec<super::HostMutationHunk> {
    let Some(diffs) = data
        .get("meta")
        .and_then(|meta| meta.get("diffs"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    diffs
        .iter()
        .take(32)
        .filter_map(|entry| {
            let path = entry["path"]
                .as_str()
                .and_then(e_runtime::tool_data::literal_tool_path);
            let old_text = entry
                .get("oldText")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let new_text = entry
                .get("newText")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if old_text.is_some() || new_text.is_some() || path.is_some() {
                Some(super::HostMutationHunk {
                    path,
                    old_text,
                    new_text,
                })
            } else {
                None
            }
        })
        .collect()
}
