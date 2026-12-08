use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use anyhow::{bail, ensure, Context, Result};
use serde_json::json;

use super::{
    helper::{self, Session, BINARY_ENV, SESSION_ENV, SPEC_ENV},
    herdr::{Herdr, Pane},
};

pub(super) const LABEL: &str = "e editor reserve";
const STARTUP: Duration = Duration::from_secs(8);

#[derive(Default)]
struct State {
    cancelled: bool,
    directory: Option<PathBuf>,
    ready: Option<Parked>,
}

pub(in crate::file_opener) struct Owner(Reserve);

#[derive(Default, Clone)]
pub(in crate::file_opener) struct Reserve(Arc<Mutex<State>>);

pub(super) struct Parked {
    pub pane: Pane,
    pub session: Session,
    pub shell: u32,
}

impl Owner {
    pub fn start() -> io::Result<(Self, Reserve)> {
        let reserve = Reserve::default();
        let background = reserve.clone();
        thread::Builder::new()
            .name("editor-prewarm".into())
            .spawn(move || {
                if background.initialize().is_err() {
                    background.cancel();
                }
            })?;
        Ok((Self(reserve.clone()), reserve))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Reserve {
    pub(super) fn take(&self) -> Option<Parked> {
        let mut state = self.0.lock().unwrap();
        if state.ready.is_some() {
            return state.ready.take();
        }
        state.cancel();
        None
    }

    pub fn cancel(&self) {
        self.0.lock().unwrap().cancel();
    }

    pub(super) fn handoff(&self, session: &Session, pane: &Pane) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        ensure!(
            state.directory.as_deref() == Some(&session.dir),
            "Editor reserve was retired before launch"
        );
        let mut marker = tempfile::NamedTempFile::new_in(&session.dir)?;
        marker.write_all(pane.tab_id.as_bytes())?;
        marker.persist_noclobber(session.dir.join("handoff"))?;
        state.directory = None;
        Ok(())
    }

    fn initialize(&self) -> Result<()> {
        let deadline = Instant::now() + STARTUP;
        let herdr = Herdr::detect()?;
        let source = herdr.source(deadline)?;
        let cwd = env::current_dir()?;
        let command = shell_command(&cwd)?;
        let binary = env::current_exe()?;
        let session = {
            let mut state = self.0.lock().unwrap();
            if state.cancelled {
                return Ok(());
            }
            let session = Session::new()?;
            state.directory = Some(session.dir.clone());
            session
        };
        let (pane, shell) =
            self.park(&herdr, &source, &session, &cwd, &binary, command, deadline)?;
        let mut state = self.0.lock().unwrap();
        if !state.cancelled {
            state.ready = Some(Parked {
                pane,
                session,
                shell,
            });
        }
        Ok(())
    }

    fn park(
        &self,
        herdr: &Herdr,
        source: &Pane,
        session: &Session,
        cwd: &Path,
        binary: &Path,
        command: Vec<String>,
        deadline: Instant,
    ) -> Result<(Pane, u32)> {
        let args = json!({
            "workspace_id": source.workspace_id,
            "tab_label": LABEL,
            "focus": false,
            "root": {
                "type": "pane", "cwd": cwd, "command": command,
                "env": {
                    (SESSION_ENV): &session.id, (SPEC_ENV): session.spec(), (BINARY_ENV): binary,
                    "EAGENT_FILE_OPENER_OWNER_PID": process::id().to_string(), "BASH_ENV": ""
                }
            }
        });
        // tab.create cannot launch a cooperative shell without terminal input.
        let result = herdr.api("layout.apply", args, deadline)?;
        let layout = &result["layout"];
        let id = layout["root"]["pane_id"]
            .as_str()
            .context("Herdr did not report the parked pane")?;
        let pane = herdr
            .get(id, deadline)?
            .context("The parked pane disappeared")?;
        ensure!(
            pane.workspace_id == source.workspace_id
                && pane.tab_id != source.tab_id
                && pane.terminal_id != source.terminal_id
                && layout["tab_id"] == pane.tab_id
                && layout["root"]["type"] == "pane",
            "Herdr did not create a private editor reserve"
        );
        while Instant::now() < deadline && !self.0.lock().unwrap().cancelled {
            if let Some(pid) =
                ready_pid(session).filter(|&pid| herdr.parked(&pane, pid, deadline).is_ok())
            {
                return Ok((pane, pid));
            }
            thread::sleep(Duration::from_millis(30));
        }
        bail!("Editor reserve never became ready")
    }
}

impl State {
    fn cancel(&mut self) {
        self.cancelled = true;
        self.ready = None;
        if let Some(directory) = self.directory.take() {
            // This survives e exiting during creation. Only the parked shell can act on it.
            let _ = File::create(directory.join("retire"));
        }
    }
}

pub(super) fn ready_pid(session: &Session) -> Option<u32> {
    let mut data = String::new();
    File::open(session.dir.join("ready"))
        .ok()?
        .take(11)
        .read_to_string(&mut data)
        .ok()?;
    data.parse::<u32>().ok().filter(|&pid| pid != 0)
}

fn shell_command(cwd: &Path) -> Result<Vec<String>> {
    #[cfg(windows)]
    let (program, args): (_, &[&str]) = (
        helper::resolve_executable("pwsh", cwd)
            .or_else(|_| helper::resolve_executable("powershell", cwd))?,
        &[
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-Command",
            include_str!("park.ps1"),
        ],
    );
    #[cfg(unix)]
    let (program, args): (_, &[&str]) = (
        helper::resolve_executable("bash", cwd)?,
        &["--noprofile", "--norc", "-c", include_str!("park.sh")],
    );
    #[cfg(not(any(unix, windows)))]
    return Err(anyhow::anyhow!(
        "Editor reserves are unavailable on this platform"
    ));
    Ok(std::iter::once(
        program
            .to_str()
            .context("Cannot represent reserve shell path")?,
    )
    .chain(args.iter().copied())
    .map(str::to_owned)
    .collect())
}
