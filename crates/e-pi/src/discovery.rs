use std::{path::Path, process::Stdio, time::Duration};

use e_runtime::{agent::ModelProvider, RuntimeError, RuntimeErrorKind};
use serde::Deserialize;
use serde_json::Value;
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

use crate::{adapter::normalize_model_providers, process::PiLaunchOptions};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const HELPER: &str = include_str!("model_discovery.mjs");

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Reply {
    Models { models: Vec<Value> },
    Unsupported,
    InvalidConfig,
    NoModels,
    TooLarge,
}

/// Read Pi's configured local model catalog in `options.cwd`, without invoking
/// the CLI or constructing a session. Project/user extensions and remote-only
/// catalogs are not loaded. A successful result has at least one model, and
/// does not assert a current route or that credentials can run inference.
pub async fn discover_models(
    options: &PiLaunchOptions,
) -> Result<Vec<ModelProvider>, RuntimeError> {
    timeout(PROBE_TIMEOUT, probe(options))
        .await
        .map_err(|_| failure("Pi model discovery timed out"))?
}

async fn probe(options: &PiLaunchOptions) -> Result<Vec<ModelProvider>, RuntimeError> {
    let launch = options.clone();
    let executable = tokio::task::spawn_blocking(move || {
        launch
            .locate_executable()
            .and_then(|path| std::path::absolute(path).ok())
    })
    .await
    .map_err(|_| failure("Could not resolve the configured Pi executable"))?
    .ok_or_else(|| {
        rejected("Pi executable not found; install Pi or configure --pi or PIE_PI_COMMAND")
    })?;
    let (node, entry, kind) = match options.executable_args.as_slice() {
        [] => (Path::new("node"), executable.as_path(), "launcher"),
        [entry]
            if executable
                .file_stem()
                .is_some_and(|name| name.eq_ignore_ascii_case("node")) =>
        {
            (executable.as_path(), Path::new(entry), "entry")
        }
        _ => return Err(unsupported()),
    };
    let mut child = Command::new(node)
        .args(["--max-old-space-size=128", "--experimental-import-meta-resolve", "--input-type=module", "-e", HELPER, "--", kind])
        .arg(entry)
        .current_dir(&options.cwd)
        .env("PI_OFFLINE", "1")
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| rejected("Could not start Node.js for Pi model discovery; check the workspace and Pi's Node installation"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .expect("piped stdout")
        .take(MAX_OUTPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| failure("Could not read Pi model discovery output"))?;
    if bytes.len() > MAX_OUTPUT_BYTES {
        return Err(rejected(
            "Pi's local model catalog exceeds the discovery limit",
        ));
    }
    if !child
        .wait()
        .await
        .map_err(|_| failure("Could not await Pi model discovery"))?
        .success()
    {
        return Err(failure("Pi model discovery helper failed"));
    }
    match serde_json::from_slice(&bytes).map_err(|_| failure("Pi model discovery returned invalid metadata"))? {
        Reply::Models { models } => Ok(normalize_model_providers(&models)),
        Reply::Unsupported => Err(unsupported()),
        Reply::InvalidConfig => Err(rejected("Pi could not read its local model or authentication configuration")),
        Reply::NoModels => Err(rejected("No models with configured authentication in Pi's local catalog; remote or extension-only models cannot be discovered before attachment")),
        Reply::TooLarge => Err(rejected("Pi's local model catalog exceeds the discovery limit")),
    }
}

fn unsupported() -> RuntimeError {
    rejected("The configured Pi launcher does not expose a supported read-only Pi SDK installation")
}

fn rejected(message: &str) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::Rejected, message)
}

fn failure(message: &str) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::Transport, message)
}
