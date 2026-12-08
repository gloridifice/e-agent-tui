use std::path::PathBuf;

use anyhow::{bail, Context};
use e_runtime::{BackendId, Binding, LaunchPolicy, LaunchRequest, RuntimeHandle};

#[derive(Clone)]
pub(crate) struct NativeLaunch {
    pub backend: BackendId,
    pub cwd: PathBuf,
    executable: Option<PathBuf>,
}

impl NativeLaunch {
    pub fn defaults(backend: BackendId, cwd: PathBuf) -> Self {
        Self {
            backend,
            cwd,
            executable: match backend {
                BackendId::Codex => std::env::var_os("EAGENT_CODEX_EXECUTABLE"),
                BackendId::Antigravity => std::env::var_os("EAGENT_ANTIGRAVITY_EXECUTABLE"),
                _ => None,
            }
            .map(PathBuf::from),
        }
    }

    pub fn parse(
        backend: BackendId,
        args: Vec<String>,
        default_cwd: PathBuf,
    ) -> anyhow::Result<Self> {
        let mut cwd = None;
        let mut executable = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let target = match arg.as_str() {
                "--cwd" => &mut cwd,
                "--executable" => &mut executable,
                _ => bail!("unsupported backend option `{arg}`; see e --help"),
            };
            if target.is_some() {
                bail!("{arg} may only be supplied once");
            }
            *target = Some(PathBuf::from(
                args.next()
                    .with_context(|| format!("{arg} requires a path"))?,
            ));
        }
        let cwd = std::path::absolute(cwd.unwrap_or(default_cwd))?;
        if !cwd.is_dir() {
            bail!("the workspace directory does not exist");
        }
        if executable.as_ref().is_some_and(|path| !path.is_absolute()) {
            bail!("--executable requires an absolute native executable path");
        }
        let mut launch = Self::defaults(backend, cwd);
        launch.executable = executable.or(launch.executable);
        Ok(launch)
    }

    pub fn with_executable(mut self, executable: Option<PathBuf>) -> Self {
        self.executable = executable;
        self
    }

    pub fn locate_executable(&self) -> Option<PathBuf> {
        if self.backend == BackendId::Pi {
            return self.executable.clone().filter(|path| path.is_file());
        }
        if let Some(path) = &self.executable {
            return (path.is_absolute()
                && path.is_file()
                && (!cfg!(windows)
                    || path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))))
            .then(|| path.clone());
        }
        match self.backend {
            BackendId::Codex => e_codex::CodexFactory::locate_executable(),
            BackendId::Antigravity => e_antigravity::AntigravityFactory::locate_executable(),
            _ => None,
        }
    }

    pub async fn discover_models(
        self,
    ) -> Result<Vec<e_runtime::agent::ModelProvider>, e_runtime::RuntimeError> {
        match self.backend {
            BackendId::Codex => {
                self.executable
                    .map(e_codex::CodexFactory::new)
                    .unwrap_or_default()
                    .discover_models(&self.cwd)
                    .await
            }
            BackendId::Antigravity => {
                match self.executable {
                    Some(path) => e_antigravity::AntigravityFactory::with_executable(path)?,
                    None => e_antigravity::AntigravityFactory::new(),
                }
                .discover_models(&self.cwd)
                .await
            }
            _ => Err(e_runtime::RuntimeError::new(
                e_runtime::RuntimeErrorKind::Rejected,
                "Expected a Codex or Antigravity discovery target",
            )),
        }
    }

    pub fn open(
        self,
        binding: Binding,
        continuation: Option<e_runtime::NativeContinuation>,
        initial_route: Option<e_runtime::agent::ModelSelection>,
        policy: LaunchPolicy,
        host_mcp: Option<e_runtime::HostMcpServer>,
        system_guidance: Vec<String>,
    ) -> anyhow::Result<RuntimeHandle> {
        if self
            .executable
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
        {
            bail!(
                "Configure an absolute executable path for {}",
                self.backend.name()
            );
        }
        let factory: Box<dyn e_runtime::RuntimeFactory> = match (self.backend, self.executable) {
            (BackendId::Codex, Some(path)) => {
                Box::new(e_codex::CodexFactory::new(path).with_approval_review())
            }
            (BackendId::Codex, None) => {
                Box::new(e_codex::CodexFactory::default().with_approval_review())
            }
            (BackendId::Antigravity, Some(path)) => Box::new(
                e_antigravity::AntigravityFactory::with_executable(path)?.with_permission_review(),
            ),
            (BackendId::Antigravity, None) => {
                Box::new(e_antigravity::AntigravityFactory::new().with_permission_review())
            }
            _ => bail!("use the backend's native application runner"),
        };
        Ok(factory.open(LaunchRequest {
            binding,
            cwd: self.cwd,
            continuation,
            initial_route,
            policy,
            host_tools: Vec::new(),
            host_mcp,
            system_guidance,
        })?)
    }
}
