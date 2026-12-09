use std::path::PathBuf;

use anyhow::{bail, Context};
use e_runtime::BackendId;

pub(crate) use e_server::delegation::NativeLaunch;

pub(crate) fn parse(
    backend: BackendId,
    args: Vec<String>,
    default_cwd: PathBuf,
) -> anyhow::Result<NativeLaunch> {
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
    let launch = NativeLaunch::defaults(backend, cwd);
    Ok(match executable {
        Some(path) => launch.with_executable(Some(path)),
        None => launch,
    })
}
