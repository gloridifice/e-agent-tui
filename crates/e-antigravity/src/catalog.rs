use std::collections::HashSet;

use e_runtime::{
    agent::{
        CatalogEvent, ModelDescriptor, ModelProvider, ModelReasoning, ModelSelection,
        ReasoningEffort,
    },
    RuntimeError, RuntimeErrorKind,
};
use serde_json::{json, Value};

use crate::{
    transport::error,
    wire::{bounded, valid_id},
};

pub(crate) const PROVIDER: &str = "antigravity";
const MAX_OPTIONS: usize = 256;

#[derive(Default)]
pub(crate) struct Catalog {
    pub model: Option<Selection>,
    pub effort: Option<Selection>,
    pub mode: Option<Selection>,
}

pub(crate) struct Selection {
    config_id: Option<String>,
    pub current: String,
    choices: Vec<Choice>,
}

struct Choice {
    id: String,
    name: String,
    description: Option<String>,
}

impl Selection {
    pub(crate) fn mutation(
        &self,
        session: &str,
        value: &str,
        field: Field,
    ) -> Result<(&'static str, Value), RuntimeError> {
        if !self.choices.iter().any(|choice| choice.id == value) {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "Requested Antigravity selection is not in the native catalog",
            ));
        }
        if let Some(id) = &self.config_id {
            return Ok((
                "session/set_config_option",
                json!({"sessionId":session,"configId":id,"value":value}),
            ));
        }
        match field {
            Field::Model => Ok((
                "session/set_model",
                json!({"sessionId":session,"modelId":value}),
            )),
            Field::Effort => Err(error(
                RuntimeErrorKind::Unsupported,
                "No independent Antigravity effort selection",
            )),
        }
    }

    pub(crate) fn descriptions(&self) -> String {
        self.choices
            .iter()
            .map(|choice| format!("{} — {}", choice.id, choice.name))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Model,
    Effort,
}

impl Catalog {
    pub(crate) fn from_setup(value: &Value) -> Self {
        let mut catalog = Self {
            model: legacy(
                value.get("models"),
                "currentModelId",
                "availableModels",
                "modelId",
            ),
            mode: legacy(value.get("modes"), "currentModeId", "availableModes", "id"),
            effort: None,
        };
        if let Some(config) = value.get("configOptions").and_then(Value::as_array) {
            catalog.apply_config(config);
        }
        catalog
    }

    pub(crate) fn apply_config(&mut self, options: &[Value]) {
        let model = config_selection(options, "model");
        let mode = config_selection(options, "mode");
        if model.is_some()
            || self
                .model
                .as_ref()
                .is_some_and(|model| model.config_id.is_some())
        {
            self.model = model;
        }
        if mode.is_some()
            || self
                .mode
                .as_ref()
                .is_some_and(|mode| mode.config_id.is_some())
        {
            self.mode = mode;
        }
        self.effort = config_selection(options, "thought_level");
    }

    pub(crate) fn route(&self) -> Option<ModelSelection> {
        Some(ModelSelection {
            provider: PROVIDER.into(),
            model: self.model.as_ref()?.current.clone(),
            reasoning_effort: self.effort.as_ref().map(|effort| effort.current.clone()),
        })
    }

    pub(crate) fn models(&self) -> CatalogEvent {
        let providers = self
            .model
            .as_ref()
            .map(|model| ModelProvider {
                id: PROVIDER.into(),
                name: "Antigravity".into(),
                models: model
                    .choices
                    .iter()
                    .map(|choice| ModelDescriptor {
                        id: choice.id.clone(),
                        name: choice.name.clone(),
                        description: choice.description.clone(),
                        context_window: None,
                        // The session reports effort only for the currently selected model.
                        reasoning: (choice.id == model.current)
                            .then(|| {
                                self.effort.as_ref().map(|effort| ModelReasoning {
                                    efforts: effort
                                        .choices
                                        .iter()
                                        .map(|choice| ReasoningEffort {
                                            id: choice.id.clone(),
                                            name: choice.name.clone(),
                                            description: choice.description.clone(),
                                        })
                                        .collect(),
                                    default_effort: None,
                                })
                            })
                            .flatten(),
                    })
                    .collect(),
            })
            .into_iter()
            .collect();
        CatalogEvent::Models {
            providers,
            current: self.route(),
        }
    }

    pub(crate) fn get(&self, field: Field) -> Option<&Selection> {
        match field {
            Field::Model => self.model.as_ref(),
            Field::Effort => self.effort.as_ref(),
        }
    }

    pub(crate) fn apply_mutation(
        &mut self,
        field: Field,
        method: &str,
        target: &str,
        value: &Value,
    ) -> Result<(), RuntimeError> {
        if method == "session/set_config_option" {
            self.apply_config(
                value
                    .get("configOptions")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        error(
                            RuntimeErrorKind::Uncertain,
                            "ACP configuration mutation did not return the updated catalog",
                        )
                    })?,
            );
            if self
                .get(field)
                .is_none_or(|selected| selected.current != target)
            {
                return Err(error(
                    RuntimeErrorKind::Uncertain,
                    "ACP did not confirm the requested selection",
                ));
            }
        } else {
            let selection = match field {
                Field::Model => &mut self.model,
                Field::Effort => &mut self.effort,
            };
            selection
                .as_mut()
                .ok_or_else(|| {
                    error(
                        RuntimeErrorKind::Uncertain,
                        "ACP selection disappeared during mutation",
                    )
                })?
                .current = target.into();
            if matches!(field, Field::Model) {
                self.effort = None;
            }
        }
        Ok(())
    }
}

fn config_selection(options: &[Value], category: &str) -> Option<Selection> {
    let mut entries = options.iter().filter(|op| {
        op.get("type").and_then(Value::as_str) == Some("select")
            && (op.get("category").and_then(Value::as_str) == Some(category)
                || op.get("id").and_then(Value::as_str) == Some(category))
    });
    let entry = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    let id = entry.get("id")?.as_str()?.to_owned();
    if !valid_id(&id) {
        return None;
    }
    let current = entry.get("currentValue")?.as_str()?;
    let available = entry.get("options")?.as_array()?;
    let choices =
        available.iter().flat_map(
            |value| match value.get("options").and_then(Value::as_array) {
                Some(group) => group.as_slice(),
                None => std::slice::from_ref(value),
            },
        );
    selection(Some(id), current, choices, "value")
}

fn legacy(value: Option<&Value>, current: &str, choices: &str, id_key: &str) -> Option<Selection> {
    let value = value?;
    selection(
        None,
        value.get(current)?.as_str()?,
        value.get(choices)?.as_array()?.iter(),
        id_key,
    )
}

fn selection<'a>(
    config_id: Option<String>,
    current: &str,
    choices: impl Iterator<Item = &'a Value>,
    id_key: &str,
) -> Option<Selection> {
    if !valid_id(current) {
        return None;
    }
    let mut ids = HashSet::new();
    let mut result = Vec::new();
    for entry in choices {
        let id = entry.get(id_key)?.as_str()?;
        if result.len() >= MAX_OPTIONS || !valid_id(id) || !ids.insert(id) {
            return None;
        }
        result.push(Choice {
            id: id.into(),
            name: bounded(entry.get("name").and_then(Value::as_str).unwrap_or(id), 256),
            description: entry
                .get("description")
                .and_then(Value::as_str)
                .map(|s| bounded(s, 1024)),
        });
    }
    Some(Selection {
        config_id,
        current: current.into(),
        choices: result,
    })
}
