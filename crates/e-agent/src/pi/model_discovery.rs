use super::*;
use e_agent::storage::Store;
use e_runtime::{agent::ModelProvider, BackendId, RuntimeError, RuntimeErrorKind};
use e_tui::model_picker::ModelDiscovery;
use std::path::PathBuf;
use tokio::task::JoinSet;

type Catalog = Result<Vec<ModelProvider>, RuntimeError>;

pub(super) async fn cached(store: &Store) -> Vec<(BackendId, ModelDiscovery)> {
    store
        .detached_model_catalogs()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, providers)| !providers.is_empty())
        .map(|(backend, providers)| {
            (
                backend,
                ModelDiscovery::Cached {
                    providers,
                    refresh_error: None,
                },
            )
        })
        .collect()
}

pub(super) fn start(
    options: &LaunchOptions,
    cwd: PathBuf,
    store: &Store,
) -> JoinSet<(BackendId, Catalog)> {
    let mut probes = JoinSet::new();
    for agent in [
        BackendId::Pi,
        BackendId::Dsh,
        BackendId::Codex,
        BackendId::Antigravity,
    ] {
        let mut options = options.clone();
        let cwd = cwd.clone();
        let store = store.clone();
        probes.spawn(async move {
            let result = match agent {
                BackendId::Pi => {
                    options.pi.cwd = cwd;
                    e_server::composition::pi::discover_models(&options.pi).await
                }
                BackendId::Dsh => {
                    e_server::composition::dsh::discover_models(&options.dsh_url).await
                }
                BackendId::Codex | BackendId::Antigravity => {
                    options.native_launch(agent, &cwd).discover_models().await
                }
            };
            if let Ok(providers) = &result {
                let _ = store.save_detached_model_catalog(agent, providers).await;
            }
            (agent, result)
        });
    }
    probes
}

pub(super) fn publish(
    discovered: &mut Vec<(BackendId, ModelDiscovery)>,
    backend: BackendId,
    result: Catalog,
) {
    let previous = discovered
        .iter()
        .rev()
        .find_map(|(agent, status)| (*agent == backend).then_some(status));
    let status = match result {
        Ok(providers) => ModelDiscovery::Available {
            note: providers
                .is_empty()
                .then(|| "No detached model catalog; use the backend default".into()),
            providers,
        },
        Err(error) => match previous.map(ModelDiscovery::providers) {
            Some(providers) if !providers.is_empty() => ModelDiscovery::Cached {
                providers: providers.to_vec(),
                refresh_error: Some(error.message),
            },
            _ if error.kind == RuntimeErrorKind::Unsupported => ModelDiscovery::Available {
                providers: Vec::new(),
                note: Some(error.message),
            },
            _ => ModelDiscovery::Unavailable {
                reason: error.message,
            },
        },
    };
    discovered.push((backend, status));
}
