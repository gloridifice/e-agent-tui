//! Library adapter for the user-installed Antigravity CLI (`agy acp`).

mod catalog;
mod session;
mod transport;
mod wire;

use std::path::{Path, PathBuf};

use e_runtime::{
    spawn_runtime, BackendId, LaunchPolicy, LaunchRequest, RuntimeError, RuntimeErrorKind,
    RuntimeFactory, RuntimeHandle,
};

use crate::{catalog::PROVIDER, transport::error};

#[derive(Default)]
pub struct AntigravityFactory {
    executable: Option<PathBuf>,
    permission_review: bool,
}

impl AntigravityFactory {
    pub fn locate_executable() -> Option<std::path::PathBuf> {
        transport::discover()
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Select an existing native executable without changing PATH or native settings.
    pub fn with_executable(executable: impl AsRef<Path>) -> Result<Self, RuntimeError> {
        let executable = executable.as_ref();
        if !executable.is_absolute() {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "agy executable path must be absolute",
            ));
        }
        #[cfg(windows)]
        if !executable
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "Use the native agy.exe, not a shell launcher",
            ));
        }
        Ok(Self {
            executable: Some(executable.to_owned()),
            ..Self::default()
        })
    }

    /// Opt in only for clients that show complete approval details, obtain
    /// explicit one-time consent, and clear retired decisions.
    pub fn with_permission_review(mut self) -> Self {
        self.permission_review = true;
        self
    }
}

impl RuntimeFactory for AntigravityFactory {
    fn backend(&self) -> BackendId {
        BackendId::Antigravity
    }

    fn open(&self, launch: LaunchRequest) -> Result<RuntimeHandle, RuntimeError> {
        if !launch.cwd.is_absolute() || launch.cwd.to_str().is_none() {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "Antigravity requires an absolute UTF-8 workspace path",
            ));
        }
        if launch.continuation.as_ref().is_some_and(|item| {
            item.backend != self.backend()
                || item.resume_ref != item.source_id
                || !wire::valid_id(&item.resume_ref)
        }) {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "Invalid Antigravity continuation",
            ));
        }
        if let Some(route) = &launch.initial_route {
            if route.provider != PROVIDER
                || !wire::valid_id(&route.model)
                || route
                    .reasoning_effort
                    .as_deref()
                    .is_some_and(|id| !wire::valid_id(id))
            {
                return Err(error(
                    RuntimeErrorKind::Rejected,
                    "Invalid Antigravity route",
                ));
            }
        }
        if launch.policy != LaunchPolicy::NativeDefault {
            return Err(error(
                RuntimeErrorKind::Unsupported,
                "Antigravity cannot enforce a scoped launch policy",
            ));
        }
        if launch
            .system_guidance
            .iter()
            .any(|section| section.len() > e_runtime::delegation_guidance::MAX_SECTION_BYTES)
        {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "Antigravity guidance section exceeds 4,000 UTF-8 bytes",
            ));
        }
        if !launch.host_tools.is_empty() {
            return Err(error(
                RuntimeErrorKind::Unsupported,
                "Dynamic host tools are not qualified for Antigravity ACP",
            ));
        }
        let executable = self.executable.clone();
        let permission_review = self.permission_review;
        Ok(spawn_runtime(launch.binding, |endpoint| {
            session::run(executable, launch, permission_review, endpoint)
        }))
    }
}
