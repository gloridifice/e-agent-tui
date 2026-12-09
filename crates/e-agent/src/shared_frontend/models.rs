use std::path::PathBuf;

use e_agent::storage::Store;
use e_runtime::{BackendId, RuntimeErrorKind};
use e_server::{composition::pi, delegation::NativeLaunch};
use e_tui::model_picker::ModelDiscovery;
use tokio::task::JoinSet;

pub(super) fn probe(
    root: PathBuf,
    cwd: PathBuf,
    executable: Option<(BackendId, PathBuf)>,
) -> JoinSet<(BackendId, ModelDiscovery)> {
    let mut probes = JoinSet::new();
    for backend in [BackendId::Pi, BackendId::Codex, BackendId::Antigravity] {
        let root = root.clone();
        let cwd = cwd.clone();
        let executable = executable
            .as_ref()
            .filter(|(owner, _)| *owner == backend)
            .map(|(_, path)| path.clone());
        probes.spawn(async move {
            let result = if backend == BackendId::Pi {
                let mut options = pi::process::PiLaunchOptions::for_cwd(cwd);
                if let Some(path) = executable {
                    options.executable = path.to_string_lossy().into_owned();
                }
                pi::discover_models(&options).await
            } else {
                let mut launch = NativeLaunch::defaults(backend, cwd);
                if executable.is_some() {
                    launch = launch.with_executable(executable);
                }
                launch.discover_models().await
            };
            let status = match result {
                Ok(providers) => ModelDiscovery::Available {
                    note: providers
                        .is_empty()
                        .then(|| "No detached model catalog; use the backend default".into()),
                    providers,
                },
                Err(error) => {
                    let cached = match Store::open(Some(root)).await {
                        Ok(store) => store.detached_model_catalogs().await.unwrap_or_default(),
                        Err(_) => Vec::new(),
                    };
                    match cached
                        .into_iter()
                        .find(|(agent, providers)| *agent == backend && !providers.is_empty())
                    {
                        Some((_, providers)) => ModelDiscovery::Cached {
                            providers,
                            refresh_error: Some(error.message),
                        },
                        None if error.kind == RuntimeErrorKind::Unsupported => {
                            ModelDiscovery::Available {
                                providers: Vec::new(),
                                note: Some(error.message),
                            }
                        }
                        None => ModelDiscovery::Unavailable {
                            reason: error.message,
                        },
                    }
                }
            };
            (backend, status)
        });
    }
    probes
}
