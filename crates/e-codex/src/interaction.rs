use std::collections::{HashMap, HashSet};

use e_runtime::{
    agent::{InteractionEvent, Question, QuestionOption, ToolCapability},
    QuestionAnswer, RuntimeError,
    RuntimeErrorKind::Rejected,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::wire::{Id, Wire};

pub(crate) struct Pending {
    pub wire_id: Id,
    pub local_id: String,
    pub kind: Kind,
    pub answered: bool,
}

pub(crate) enum Kind {
    Approval,
    Questions(Vec<NativeQuestion>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativeQuestion {
    id: String,
    header: String,
    question: String,
    options: Option<Vec<NativeOption>>,
    #[serde(default)]
    is_other: bool,
    #[serde(default)]
    is_secret: bool,
}

#[derive(Deserialize)]
struct NativeOption {
    label: String,
    description: String,
}

pub(crate) fn present(
    method: &str,
    params: &Value,
    local_id: &str,
    thread: &str,
) -> Option<(Kind, InteractionEvent)> {
    match method {
        "item/commandExecution/requestApproval" => {
            let command = params.get("command")?.as_str()?;
            let cwd = params.get("cwd")?.as_str()?;
            let kind = params.get("kind").map_or(Some("command"), Value::as_str)?;
            if kind != "command"
                || [
                    "approvalId",
                    "environmentId",
                    "networkApprovalContext",
                    "additionalPermissions",
                    "proposedExecpolicyAmendment",
                    "proposedNetworkPolicyAmendments",
                ]
                .iter()
                .any(|field| params.get(field).is_some_and(|value| !value.is_null()))
                || params.get("availableDecisions").is_some_and(|value| {
                    !value.is_null()
                        && !value.as_array().is_some_and(|choices| {
                            choices
                                .iter()
                                .any(|choice| choice.as_str() == Some("accept"))
                        })
                })
                || command.trim().is_empty()
                || !std::path::Path::new(cwd).is_absolute()
                || !reviewable(command)
                || !reviewable(cwd)
            {
                return None;
            }
            let reason = match params.get("reason") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(reason)) if reviewable(reason) => {
                    format!("\nNative reason: {reason}")
                }
                _ => return None,
            };
            Some((
                Kind::Approval,
                InteractionEvent::Approval {
                    id: local_id.into(),
                    capability: ToolCapability::Command,
                    label: command.into(),
                    reason: format!("Codex requests one-time command approval in {cwd}{reason}"),
                },
            ))
        }
        "item/tool/requestUserInput" => {
            let questions: Vec<NativeQuestion> =
                serde_json::from_value(params.get("questions")?.clone()).ok()?;
            let mut ids = HashSet::new();
            if questions.is_empty()
                || questions.len() > 16
                || questions.iter().any(|q| {
                    let mut labels = HashSet::new();
                    q.is_secret
                        || !ids.insert(&q.id)
                        || q.id.is_empty()
                        || q.id.len() > 128
                        || q.header.len() > 1024
                        || q.question.len() > 4096
                        || q.options.as_ref().is_some_and(|options| {
                            options.is_empty()
                                || options.len() > 16
                                || options.iter().any(|o| {
                                    !labels.insert(&o.label)
                                        || o.label.is_empty()
                                        || o.label.len() > 512
                                        || o.description.len() > 2048
                                })
                        })
                })
            {
                return None;
            }
            // The shared UI offers custom text for choices. Validate 'isOther'
            // on submission; never coerce unsupported custom text into a choice.
            let semantic = questions
                .iter()
                .map(|q| Question {
                    id: q.id.clone(),
                    header: Some(q.header.clone()),
                    question: q.question.clone(),
                    options: q.options.as_ref().map(|opts| {
                        opts.iter()
                            .map(|o| QuestionOption {
                                label: o.label.clone(),
                                description: Some(o.description.clone()),
                            })
                            .collect()
                    }),
                    multi_select: false,
                })
                .collect();
            Some((
                Kind::Questions(questions),
                InteractionEvent::Question {
                    request_id: local_id.into(),
                    session_id: thread.into(),
                    questions: semantic,
                },
            ))
        }
        _ => None,
    }
}

fn reviewable(text: &str) -> bool {
    text.len() <= 4096
        && !text.chars().any(|ch| {
            ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(crate) async fn decline(wire: &mut Wire, id: Id, method: &str) -> Result<(), RuntimeError> {
    let result = match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            json!({"decision":"decline"})
        }
        "item/permissions/requestApproval" => json!({"permissions":{},"scope":"turn"}),
        "item/tool/requestUserInput" => json!({"answers":{}}),
        "item/tool/call" => {
            json!({"contentItems":[{"type":"inputText","text":"Host tool is not registered for this binding"}],"success":false})
        }
        _ => return wire.refuse(id).await,
    };
    wire.reply(id, result).await
}

pub(crate) fn answers(
    questions: &[NativeQuestion],
    responses: Vec<QuestionAnswer>,
) -> Result<Value, RuntimeError> {
    let invalid = || {
        RuntimeError::new(
            Rejected,
            "Answer each Codex question once with a listed choice or permitted text",
        )
    };
    if responses.len() != questions.len() {
        return Err(invalid());
    }
    let mut answers = HashMap::new();
    for mut response in responses {
        let q = questions
            .iter()
            .find(|q| q.id == response.id)
            .ok_or_else(invalid)?;
        let value = match (response.selected.len(), response.custom.take(), &q.options) {
            (0, Some(text), _)
                if text.len() <= 8192
                    && !text.is_empty()
                    && (q.is_other || q.options.is_none()) =>
            {
                text
            }
            (1, None, Some(options))
                if options.iter().any(|opt| opt.label == response.selected[0]) =>
            {
                response.selected.pop().ok_or_else(invalid)?
            }
            _ => return Err(invalid()),
        };
        if answers
            .insert(response.id, json!({"answers":[value]}))
            .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(json!({"answers":answers}))
}
