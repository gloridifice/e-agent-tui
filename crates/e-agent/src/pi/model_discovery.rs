use super::*;
use e_runtime::{agent::ModelProvider, BackendId, RuntimeError, RuntimeErrorKind};
use e_tui::model_picker::ModelDiscovery;
use std::path::PathBuf;
use tokio::task::JoinSet;

pub(super) fn start(options: &LaunchOptions, cwd: PathBuf) -> JoinSet<(BackendId, ModelDiscovery)> {
    let mut probes = JoinSet::new();
    for agent in [
        BackendId::Pi,
        BackendId::Dsh,
        BackendId::Codex,
        BackendId::Antigravity,
    ] {
        let mut options = options.clone();
        let cwd = cwd.clone();
        probes.spawn(async move {
            let result: Result<Vec<ModelProvider>, RuntimeError> = match agent {
                BackendId::Pi => {
                    options.pi.cwd = cwd;
                    e_pi::discover_models(&options.pi).await
                }
                BackendId::Dsh => e_dsh::discover_models(&options.dsh_url).await,
                BackendId::Codex | BackendId::Antigravity => {
                    options.native_launch(agent, &cwd).discover_models().await
                }
            };
            let status = match result {
                Ok(providers) => ModelDiscovery::Available {
                    note: providers
                        .is_empty()
                        .then(|| "No detached model catalog; use the backend default".into()),
                    providers,
                },
                Err(error) if error.kind == RuntimeErrorKind::Unsupported => {
                    ModelDiscovery::Available {
                        providers: Vec::new(),
                        note: Some(error.message),
                    }
                }
                Err(error) => ModelDiscovery::Unavailable {
                    reason: error.message,
                },
            };
            (agent, status)
        });
    }
    probes
}
