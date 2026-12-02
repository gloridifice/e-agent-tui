use std::path::PathBuf;

use anyhow::{bail, Context};
use e_runtime::{BackendId, Binding, LaunchRequest, RuntimeHandle};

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
            executable: None,
        }
    }

    pub fn parse(backend: BackendId, args: Vec<String>) -> anyhow::Result<Self> {
        let mut cwd = None;
        let mut executable = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let target = match arg.as_str() {
                "--cwd" => &mut cwd,
                "--executable" => &mut executable,
                _ => bail!("unsupported backend option `{arg}`; see eagent --help"),
            };
            if target.is_some() {
                bail!("{arg} may only be supplied once");
            }
            *target = Some(PathBuf::from(
                args.next()
                    .with_context(|| format!("{arg} requires a path"))?,
            ));
        }
        let cwd = std::path::absolute(cwd.unwrap_or(std::env::current_dir()?))?;
        if !cwd.is_dir() {
            bail!("the workspace directory does not exist");
        }
        if executable.as_ref().is_some_and(|path| !path.is_absolute()) {
            bail!("--executable requires an absolute native executable path");
        }
        Ok(Self {
            backend,
            cwd,
            executable,
        })
    }

    pub fn open(self, binding: Binding) -> anyhow::Result<RuntimeHandle> {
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
            continuation: None,
            initial_route: None,
            policy: Default::default(),
            host_tools: Vec::new(),
        })?)
    }
}
