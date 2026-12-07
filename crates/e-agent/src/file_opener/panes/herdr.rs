use std::{
    env,
    ffi::{OsStr, OsString},
    path::Path,
    process::{self, Command},
    time::Instant,
};

use anyhow::{bail, ensure, Context, Result};
use e_tui::file_opener::PaneOptions;
use serde::Deserialize;
use serde_json::Value;

use super::helper::{self, Identity, Session, BINARY_ENV, SESSION_ENV, SPEC_ENV};

pub(super) struct Herdr {
    binary: OsString,
    socket: OsString,
    source: String,
}

#[derive(Deserialize)]
pub(super) struct Pane {
    pub pane_id: String,
    pub terminal_id: String,
    pub(super) tab_id: String,
    pub(super) workspace_id: String,
}

#[derive(Deserialize)]
struct ProcessInfo {
    pane_id: String,
    shell_pid: Option<u32>,
    foreground_process_group_id: Option<u32>,
    foreground_processes: Vec<Foreground>,
}

#[derive(Deserialize)]
struct Foreground {
    pid: u32,
    name: String,
}

fn pane_id(value: &str) -> bool {
    value.split_once(':').is_some_and(|(work, pane)| {
        let segment = |value: &str, prefix| {
            value.strip_prefix(prefix).is_some_and(|value| {
                !value.is_empty()
                    && value.len() <= 32
                    && value.bytes().all(|b| b.is_ascii_alphanumeric())
            })
        };
        segment(work, 'w') && segment(pane, 'p')
    })
}

fn valid_pane(pane: &Pane) -> bool {
    pane_id(&pane.pane_id) && pane.terminal_id.starts_with("term_") && pane.terminal_id.len() <= 128
}

impl Herdr {
    pub fn detect() -> Result<Self> {
        ensure!(
            env::var("HERDR_ENV").as_deref() == Ok("1"),
            "Pane file handlers require Herdr"
        );
        let source = env::var("HERDR_PANE_ID").context("Missing Herdr source pane identity")?;
        ensure!(pane_id(&source), "Invalid Herdr source pane identity");
        let socket = env::var_os("HERDR_SOCKET_PATH").context("Missing Herdr socket binding")?;
        ensure!(
            Path::new(&socket).is_absolute(),
            "Invalid Herdr socket binding"
        );
        let binary = env::var_os("HERDR_BIN_PATH").context("Missing Herdr executable binding")?;
        ensure!(
            Path::new(&binary).is_absolute(),
            "Invalid Herdr executable binding"
        );
        Ok(Self {
            binary,
            socket,
            source,
        })
    }

    fn run<I, A>(&self, args: I, deadline: Instant) -> Result<(bool, Vec<u8>)>
    where
        I: IntoIterator<Item = A>,
        A: AsRef<OsStr>,
    {
        let mut command = Command::new(&self.binary);
        command.args(args).env("HERDR_SOCKET_PATH", &self.socket);
        let (status, output) = helper::bounded(command, deadline)?;
        Ok((status.success(), output))
    }

    fn request(&self, args: &[&str], deadline: Instant) -> Result<Value> {
        let (ok, output) = self.run(args, deadline)?;
        let shape: Value =
            serde_json::from_slice(&output).context("Unrecognized Herdr response")?;
        if let Some(result) = shape.get("result").filter(|_| ok) {
            return Ok(result.clone());
        }
        if let Some(code) = shape["error"]["code"].as_str() {
            bail!(HerdrError(code.to_owned()));
        }
        bail!("Herdr did not confirm the command outcome")
    }

    pub fn get(&self, id: &str, deadline: Instant) -> Result<Option<Pane>> {
        let result = match self.request(&["pane", "get", id], deadline) {
            Ok(result) => result,
            Err(error)
                if error
                    .downcast_ref::<HerdrError>()
                    .is_some_and(|e| e.0 == "pane_not_found") =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let pane: Pane = serde_json::from_value(result["pane"].clone())?;
        ensure!(
            valid_pane(&pane) && pane.pane_id == id,
            "Herdr returned an unrelated pane"
        );
        Ok(Some(pane))
    }

    pub fn terminal_exists(&self, terminal: &str, deadline: Instant) -> Result<bool> {
        let result = self.request(&["pane", "list"], deadline)?;
        let panes: Vec<Pane> = serde_json::from_value(result["panes"].clone())?;
        ensure!(
            panes.iter().all(valid_pane),
            "Unrecognized Herdr pane listing"
        );
        Ok(panes.iter().any(|pane| pane.terminal_id == terminal))
    }

    pub fn source(&self, deadline: Instant) -> Result<Pane> {
        let pane = self
            .get(&self.source, deadline)?
            .context("Herdr source pane is gone")?;
        let info = self.process_info(&pane, deadline)?;
        #[cfg(unix)]
        // SAFETY: getpgrp queries the current process only.
        let owned = info.foreground_process_group_id == Some(unsafe { libc::getpgrp() } as u32)
            || info
                .foreground_processes
                .iter()
                .any(|item| item.pid == process::id());
        #[cfg(windows)]
        let owned = info
            .shell_pid
            .is_some_and(|shell| helper::descends_from(process::id(), shell));
        #[cfg(not(any(unix, windows)))]
        let owned = false;
        ensure!(owned, "Cannot verify Herdr source pane identity");
        Ok(pane)
    }

    pub fn split(
        &self,
        source: &Pane,
        options: &PaneOptions,
        cwd: &Path,
        session: &Session,
        deadline: Instant,
    ) -> Result<Pane> {
        let ratio = options.ratio.to_string();
        let binary = env::current_exe()?;
        let spec = session.spec();
        let binary = binary
            .to_str()
            .context("Cannot represent e executable in Herdr environment")?;
        let spec = spec
            .to_str()
            .context("Cannot represent editor session in Herdr environment")?;
        let cwd = cwd
            .to_str()
            .context("Cannot represent editor directory in Herdr")?;
        let session_env = format!("{SESSION_ENV}={}", session.id);
        let spec_env = format!("{SPEC_ENV}={spec}");
        let binary_env = format!("{BINARY_ENV}={binary}");
        let focus = if options.focus_on_launch {
            "--focus"
        } else {
            "--no-focus"
        };
        let result = self.request(
            &[
                "pane",
                "split",
                "--pane",
                &source.pane_id,
                "--direction",
                options.direction.name(),
                "--ratio",
                &ratio,
                "--cwd",
                cwd,
                "--env",
                &session_env,
                "--env",
                &spec_env,
                "--env",
                &binary_env,
                focus,
            ],
            deadline,
        )?;
        let pane: Pane = serde_json::from_value(result["pane"].clone())?;
        ensure!(
            valid_pane(&pane)
                && pane.pane_id != source.pane_id
                && pane.terminal_id != source.terminal_id
                && pane.tab_id == source.tab_id
                && pane.workspace_id == source.workspace_id,
            "Herdr returned an unrelated split pane"
        );
        Ok(pane)
    }

    pub fn parked(&self, pane: &Pane, shell: u32, deadline: Instant) -> Result<()> {
        let current = self
            .get(&pane.pane_id, deadline)?
            .context("Editor reserve disappeared")?;
        ensure!(
            current.terminal_id == pane.terminal_id
                && current.tab_id == pane.tab_id
                && current.workspace_id == pane.workspace_id,
            "Editor reserve moved"
        );
        let tab = self.request(&["tab", "get", &pane.tab_id], deadline)?;
        let tab = &tab["tab"];
        ensure!(
            tab["tab_id"] == pane.tab_id
                && tab["workspace_id"] == pane.workspace_id
                && tab["pane_count"] == 1
                && tab["focused"] == false
                && tab["label"] == super::reserve::LABEL,
            "The editor reserve tab changed"
        );
        ensure!(
            self.launch_shell(pane, deadline)?.0 == shell,
            "Editor reserve shell changed"
        );
        Ok(())
    }

    pub fn move_reserve(
        &self,
        pane: &Pane,
        source: &Pane,
        options: &PaneOptions,
        deadline: Instant,
    ) -> Result<Pane> {
        let ratio = options.ratio.to_string();
        let focus = if options.focus_on_launch {
            "--focus"
        } else {
            "--no-focus"
        };
        let result = self.request(
            &[
                "pane",
                "move",
                &pane.pane_id,
                "--tab",
                &source.tab_id,
                "--split",
                options.direction.name(),
                "--target-pane",
                &source.pane_id,
                "--ratio",
                &ratio,
                focus,
            ],
            deadline,
        )?;
        let moved = &result["move_result"];
        let next: Pane = serde_json::from_value(moved["pane"].clone())?;
        ensure!(
            valid_pane(&next)
                && moved["changed"] == true
                && moved["previous_pane_id"] == pane.pane_id
                && moved["previous_tab_id"] == pane.tab_id
                && next.terminal_id == pane.terminal_id
                && next.pane_id != source.pane_id
                && next.workspace_id == source.workspace_id
                && next.tab_id == source.tab_id,
            "Herdr did not confirm the editor reserve move"
        );
        Ok(next)
    }

    fn process_info(&self, pane: &Pane, deadline: Instant) -> Result<ProcessInfo> {
        let result = self.request(&["pane", "process-info", "--pane", &pane.pane_id], deadline)?;
        let info: ProcessInfo = serde_json::from_value(result["process_info"].clone())?;
        ensure!(
            info.pane_id == pane.pane_id,
            "Herdr returned unrelated process data"
        );
        Ok(info)
    }

    fn same_pane(&self, pane: &Pane, deadline: Instant) -> Result<()> {
        let current = self
            .get(&pane.pane_id, deadline)?
            .context("Herdr editor pane is gone")?;
        ensure!(
            current.terminal_id == pane.terminal_id,
            "Herdr editor pane identity changed"
        );
        Ok(())
    }

    pub fn launch_shell(&self, pane: &Pane, deadline: Instant) -> Result<(u32, &'static str)> {
        self.same_pane(pane, deadline)?;
        let info = self.process_info(pane, deadline)?;
        let shell = info
            .shell_pid
            .context("Herdr did not report an editor pane shell")?;
        let [process] = &info.foreground_processes[..] else {
            bail!("Unconfirmed editor shell foreground");
        };
        ensure!(
            process.pid == shell && info.foreground_process_group_id == Some(shell),
            "Unconfirmed editor shell foreground"
        );
        let name = process.name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        match name {
            "pwsh" | "powershell" if cfg!(windows) => Ok((shell, "pwsh")),
            "sh" | "bash" | "dash" | "zsh" | "ksh" | "fish" if cfg!(unix) => Ok((shell, "sh")),
            _ => bail!("Cannot safely bootstrap an editor from Herdr shell {name:?}"),
        }
    }

    pub fn launch(
        &self,
        pane: &Pane,
        shell: u32,
        kind: &str,
        session: &Session,
        deadline: Instant,
    ) -> Result<()> {
        ensure!(
            self.launch_shell(pane, deadline)? == (shell, kind),
            "Herdr editor shell changed before launch"
        );
        // Only fixed helper entrypoint and a generated identity go into the shell.
        let text = if kind == "pwsh" {
            format!(
                "if ($env:{SESSION_ENV} -ceq '{}') {{ & $env:{BINARY_ENV} --internal-file-opener-pane; exit $LASTEXITCODE }}",
                session.id
            )
        } else {
            format!("exec \"${BINARY_ENV}\" --internal-file-opener-pane")
        };
        self.dispatch(&["pane", "run", &pane.pane_id, &text], deadline)
    }

    pub fn verify_editor(&self, pane: &Pane, identity: &Identity, deadline: Instant) -> Result<()> {
        self.same_pane(pane, deadline)?;
        ensure!(
            self.has_process(pane, identity, deadline),
            "Herdr did not verify the owned editor process"
        );
        Ok(())
    }

    pub fn has_process(&self, pane: &Pane, identity: &Identity, deadline: Instant) -> bool {
        self.process_info(pane, deadline).is_ok_and(|info| {
            if cfg!(windows) {
                // Herdr 0.9.5 on Windows reports a detected agent or the shell, not every foreground editor.
                info.shell_pid == Some(identity.shell)
                    && info.foreground_processes.iter().any(|item| {
                        [identity.shell, identity.helper, identity.editor].contains(&item.pid)
                    })
            } else {
                info.shell_pid == Some(identity.shell)
                    && info
                        .foreground_processes
                        .iter()
                        .any(|item| item.pid == identity.helper)
            }
        })
    }

    pub fn terminal_input(
        &self,
        pane: &Pane,
        identity: &Identity,
        text: bool,
        argv: &[String],
        deadline: Instant,
    ) -> Result<()> {
        self.same_pane(pane, deadline)?;
        let info = self.process_info(pane, deadline)?;
        ensure!(
            identity.terminal_ready
                && info.shell_pid == Some(identity.shell)
                && info.foreground_processes.iter().any(|item| {
                    item.pid == identity.editor
                        || (cfg!(windows) && [identity.shell, identity.helper].contains(&item.pid))
                }),
            "Herdr cannot confirm the editor owns terminal input on this platform"
        );
        ensure!(
            !argv.iter().any(|arg| arg.chars().any(char::is_control)),
            "Terminal input contains control characters"
        );
        let operation = if text { "send-text" } else { "send-keys" };
        let mut args = vec!["pane", operation, &pane.pane_id];
        args.extend(argv.iter().map(String::as_str));
        self.dispatch(&args, deadline)
    }

    fn dispatch(&self, args: &[&str], deadline: Instant) -> Result<()> {
        let (ok, _) = self.run(args, deadline)?;
        ensure!(ok, "Herdr did not acknowledge {}", args[1]);
        Ok(())
    }

    pub fn focus(&self, pane: &Pane, deadline: Instant) {
        if self.same_pane(pane, deadline).is_ok() {
            // The CLI's pane focus only accepts a direction; the published API accepts an exact pane ID.
            let _ = self.focus_exact(pane, deadline);
        }
    }

    fn focus_exact(&self, pane: &Pane, deadline: Instant) -> Result<()> {
        self.api(
            "pane.focus",
            serde_json::json!({"pane_id": pane.pane_id}),
            deadline,
        )
        .map(|_| ())
    }

    pub fn api(&self, method: &str, params: Value, deadline: Instant) -> Result<Value> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            tokio::time::timeout_at(deadline.into(), async {
                #[cfg(unix)]
                let mut connection = tokio::net::UnixStream::connect(&self.socket).await?;
                #[cfg(windows)]
                let mut connection = {
                    let mut pipe = OsString::from(r"\\.\pipe\");
                    pipe.push(&self.socket);
                    tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe)?
                };
                const ID: &str = "e:file-opener";
                let request = serde_json::json!({"id": ID, "method": method, "params": params});
                let mut data = serde_json::to_vec(&request)?;
                data.push(b'\n');
                connection.write_all(&data).await?;
                let mut reply = Vec::new();
                BufReader::new(connection.take(64 * 1024))
                    .read_until(b'\n', &mut reply)
                    .await?;
                ensure!(
                    reply.last() == Some(&b'\n'),
                    "Incomplete Herdr API response"
                );
                let reply: Value = serde_json::from_slice(&reply)?;
                ensure!(reply["id"] == ID, "Unrelated Herdr API response");
                reply
                    .get("result")
                    .cloned()
                    .with_context(|| format!("Herdr did not acknowledge {method}"))
            })
            .await?
        })
    }

    pub fn close(&self, pane: &Pane, deadline: Instant) -> Result<()> {
        self.same_pane(pane, deadline)?;
        let result = self.request(&["pane", "close", &pane.pane_id], deadline)?;
        ensure!(result["type"] == "ok", "Herdr did not confirm pane closure");
        Ok(())
    }
}

pub(super) fn split_rejected(error: &anyhow::Error) -> bool {
    error.downcast_ref::<HerdrError>().is_some_and(|error| {
        matches!(
            error.0.as_str(),
            "pane_not_found" | "pane_split_failed" | "invalid_env"
        )
    })
}

#[derive(Debug)]
struct HerdrError(String);
impl std::fmt::Display for HerdrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Herdr rejected the command ({})", self.0)
    }
}
impl std::error::Error for HerdrError {}
