use std::{collections::HashSet, path::Path, time::Duration};

use e_runtime::{agent::ModelProvider, RuntimeError};
use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;

use crate::{
    protocol::{self, Model, Page},
    wire::{decode_value, fault, Wire},
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_PROVIDERS: usize = 32;
const PAGE_SIZE: usize = 64;
const MAX_PAGES: usize = 8;
const MAX_TOTAL_MODELS: usize = 2048;

#[derive(Deserialize)]
struct Providers {
    data: Vec<Provider>,
}

#[derive(Deserialize)]
struct Provider {
    id: String,
    name: String,
}

pub(crate) async fn discover(
    executable: &Path,
    cwd: &Path,
) -> Result<Vec<ModelProvider>, RuntimeError> {
    let mut wire = Wire::spawn(executable, cwd)?;
    let result = timeout(PROBE_TIMEOUT, probe(&mut wire))
        .await
        .map_err(|_| fault("Codex model discovery deadline elapsed"))
        .and_then(|result| result);
    wire.shutdown().await?;
    result
}

async fn probe(wire: &mut Wire) -> Result<Vec<ModelProvider>, RuntimeError> {
    wire.initialize(true).await?;
    let listed: Providers = decode_value(wire.exchange("modelProvider/list", json!({})).await?)?;
    let mut seen = HashSet::new();
    if listed.data.len() > MAX_PROVIDERS
        || listed
            .data
            .iter()
            .any(|provider| !protocol::valid_id(&provider.id) || !seen.insert(provider.id.as_str()))
    {
        return Err(fault(
            "Codex returned an invalid or oversized provider directory",
        ));
    }
    let mut providers = Vec::new();
    let mut remaining = MAX_TOTAL_MODELS;
    for provider in listed.data {
        let catalog = models(wire, &provider.id, &provider.name, remaining).await?;
        remaining -= catalog.models.len();
        if !catalog.models.is_empty() {
            providers.push(catalog);
        }
    }
    Ok(providers)
}

pub(crate) async fn live_models(
    wire: &mut Wire,
    provider: &str,
) -> Result<ModelProvider, RuntimeError> {
    models(wire, provider, provider, PAGE_SIZE * MAX_PAGES).await
}

async fn models(
    wire: &mut Wire,
    provider: &str,
    name: &str,
    max_models: usize,
) -> Result<ModelProvider, RuntimeError> {
    let mut cursor = None;
    let mut cursors = HashSet::new();
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for _ in 0..MAX_PAGES {
        let page: Page<Model> = decode_value(
            wire.exchange(
                "model/list",
                json!({"cursor":cursor,"limit":PAGE_SIZE,"includeHidden":false,"modelProvider":provider}),
            )
            .await?,
        )?;
        if page.data.len() > PAGE_SIZE {
            return Err(fault("Codex exceeded the model catalog page limit"));
        }
        for model in page.data.into_iter().filter(|model| !model.hidden) {
            let model = model.descriptor()?;
            if models.len() >= max_models || !seen.insert(model.id.clone()) {
                return Err(fault(
                    "Codex returned an oversized or ambiguous model catalog",
                ));
            }
            models.push(model);
        }
        let Some(next) = page.next_cursor else {
            return Ok(ModelProvider {
                id: provider.to_owned(),
                name: protocol::label(name, provider),
                models,
            });
        };
        if next.is_empty() || next.len() > 1024 || !cursors.insert(next.clone()) {
            return Err(fault(
                "Codex returned an invalid or repeated model catalog cursor",
            ));
        }
        cursor = Some(next);
    }
    Err(fault(
        "Codex model catalog exceeded the supported page count",
    ))
}
