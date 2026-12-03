//! Library-only adapter for the official Codex app-server stdio transport.

mod history;
mod interaction;
mod policy;
mod process;
mod protocol;
mod wire;
mod worker;

use std::path::PathBuf;

use e_runtime::{
    spawn_runtime, BackendId, LaunchRequest, RuntimeError, RuntimeErrorKind, RuntimeFactory,
    RuntimeHandle,
};

/// Spawns one native Codex app-server per runtime binding.
#[derive(Clone, Default)]
pub struct CodexFactory {
    executable: Option<PathBuf>,
    command_approvals: bool,
}

impl CodexFactory {
    pub fn locate_executable() -> Option<PathBuf> {
        process::discover()
    }

    /// Use an explicit absolute path to a native Codex executable (not a shell wrapper on Windows).
    pub fn new(executable: PathBuf) -> Self {
        Self {
            executable: Some(executable),
            ..Self::default()
        }
    }

    /// Enable scoped approval review for clients that display all fields,
    /// obtain explicit consent, and handle withdrawal.
    pub fn with_approval_review(mut self) -> Self {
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
                || reference.resume_ref != reference.source_id
                || !protocol::valid_id(&reference.resume_ref)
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
        policy::validate(&launch)?;
        if launch
            .system_guidance
            .iter()
            .any(|section| section.len() > e_runtime::delegation_guidance::MAX_SECTION_BYTES)
        {
            return Err(RuntimeError::new(
                Rejected,
                "Codex guidance section exceeds 4,000 UTF-8 bytes",
            ));
        }
        if !launch.host_tools.is_empty() {
            return Err(RuntimeError::new(
                Unsupported,
                "Codex host tool registration is not qualified",
            ));
        }
        let executable = self.executable.clone();
        let command_approvals = self.command_approvals;
        Ok(spawn_runtime(launch.binding, move |endpoint| {
            worker::run(executable, command_approvals, launch, endpoint)
        }))
    }
}
