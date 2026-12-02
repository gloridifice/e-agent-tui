//! Library-only adapter for the official Codex app-server stdio transport.

mod history;
mod interaction;
mod process;
mod protocol;
mod wire;
mod worker;

use std::path::PathBuf;

use e_runtime::{
    spawn_runtime, BackendId, LaunchPolicy, LaunchRequest, RuntimeError, RuntimeErrorKind,
    RuntimeFactory, RuntimeHandle,
};

/// Spawns one native Codex app-server per runtime binding.
#[derive(Clone, Default)]
pub struct CodexFactory {
    executable: Option<PathBuf>,
    command_approvals: bool,
}

impl CodexFactory {
    /// Use an explicit absolute path to a native Codex executable (not a shell wrapper on Windows).
    pub fn new(executable: PathBuf) -> Self {
        Self {
            executable: Some(executable),
            ..Self::default()
        }
    }

    /// Allow one-time command approvals. Only use with a client that shows the
    /// complete command and working directory and explicitly obtains consent.
    pub fn with_command_approvals(mut self) -> Self {
        self.command_approvals = true;
        self
    }
}

impl RuntimeFactory for CodexFactory {
    fn backend(&self) -> BackendId {
        BackendId::Codex
    }

    fn open(&self, launch: LaunchRequest) -> Result<RuntimeHandle, RuntimeError> {
        use RuntimeErrorKind::{Rejected, Unsupported};
        if !launch.cwd.is_absolute()
            || self
                .executable
                .as_ref()
                .is_some_and(|path| !path.is_absolute())
        {
            return Err(RuntimeError::new(
                Rejected,
                "Codex requires an absolute workspace and executable path",
            ));
        }
        #[cfg(windows)]
        if self.executable.as_ref().is_some_and(|path| {
            !path
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.eq_ignore_ascii_case("exe"))
        }) {
            return Err(RuntimeError::new(
                Rejected,
                "Codex requires a native .exe on Windows",
            ));
        }
        if launch.continuation.as_ref().is_some_and(|reference| {
            reference.backend != BackendId::Codex
                || reference.token.trim().is_empty()
                || reference.token.len() > 256
        }) {
            return Err(RuntimeError::new(Rejected, "Invalid Codex continuation"));
        }
        if let Some(route) = &launch.initial_route {
            if route.provider.trim().is_empty()
                || route.model.trim().is_empty()
                || route.provider.len() > 256
                || route.model.len() > 256
            {
                return Err(RuntimeError::new(Rejected, "Invalid initial Codex route"));
            }
            if route.reasoning_effort.is_some() {
                return Err(RuntimeError::new(
                    Unsupported,
                    "Codex initial reasoning-effort override is not qualified",
                ));
            }
        }
        if launch.policy != LaunchPolicy::NativeDefault || !launch.host_tools.is_empty() {
            return Err(RuntimeError::new(
                Unsupported,
                "Codex supports native policy only; host tool registration is not qualified",
            ));
        }
        let executable = self.executable.clone();
        let command_approvals = self.command_approvals;
        Ok(spawn_runtime(launch.binding, move |endpoint| {
            worker::run(executable, command_approvals, launch, endpoint)
        }))
    }
}
