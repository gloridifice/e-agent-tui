mod helper;
mod herdr;
mod reserve;

pub(super) use reserve::Owner as WarmOwner;

use std::{
    collections::HashSet,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use anyhow::{bail, ensure, Context, Result};
use e_tui::file_opener::{PaneHandler, ProgramKind, Template, Variable};

use helper::Session;
use herdr::{Herdr, Pane};

const REGISTRY_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PANES: usize = 32;

#[derive(Default)]
pub(super) struct PaneEngine {
    panes: Vec<OwnedPane>,
    uncertain_splits: HashSet<String>,
    reserve: reserve::Reserve,
}

struct OwnedPane {
    handler: String,
    reusable: bool,
    pane: Pane,
    session: Session,
    // Never replay potentially partial terminal input.
    tainted: bool,
}

#[derive(PartialEq, Eq)]
enum State {
    Live,
    Gone,
    Uncertain,
}

impl OwnedPane {
    fn state(&self, herdr: &Herdr, deadline: Instant) -> State {
        match herdr.get(&self.pane.pane_id, deadline) {
            Ok(Some(pane)) if pane.terminal_id == self.pane.terminal_id => {
                match self.session.identity(deadline) {
                    Some(identity) if herdr.has_process(&pane, &identity, deadline) => State::Live,
                    _ => State::Uncertain,
                }
            }
            Ok(Some(_)) | Ok(None) => match herdr.terminal_exists(&self.pane.terminal_id, deadline)
            {
                Ok(false) => State::Gone,
                _ => State::Uncertain,
            },
            Err(_) => State::Uncertain,
        }
    }
}

impl PaneEngine {
    pub(super) fn with_reserve(reserve: reserve::Reserve) -> Self {
        Self {
            reserve,
            ..Self::default()
        }
    }

    pub(super) fn open(
        &mut self,
        id: &str,
        handler: &PaneHandler,
        file: &Path,
        cwd: &Path,
    ) -> Result<()> {
        let timeout = Duration::from_millis(handler.execution.command_timeout_ms);
        let herdr = Herdr::detect()?;
        if let Some(index) = self
            .panes
            .iter()
            .position(|p| handler.reuse && p.reusable && p.handler == id)
        {
            match self.panes[index].state(&herdr, Instant::now() + timeout) {
                State::Live => return self.panes[index].open(&herdr, handler, file, cwd),
                State::Uncertain => {
                    bail!("Editor pane ownership or response is unconfirmed; no command was sent")
                }
                State::Gone => self.panes.remove(index).session.remove(),
            }
        }
        ensure!(
            !self.uncertain_splits.contains(id),
            "A previous Herdr split did not confirm its outcome; inspect Herdr before restarting e"
        );
        if self.panes.len() >= MAX_PANES {
            self.count();
        }
        ensure!(
            self.panes.len() < MAX_PANES,
            "Too many editor panes; close unused panes first"
        );

        let source = herdr.source(Instant::now() + timeout)?;
        let validate = |session: &Session, pane: &str| -> Result<()> {
            let args = Args {
                file,
                cwd,
                handler: id,
                pane,
                source: &source.pane_id,
                session,
            };
            for command in std::iter::once(&handler.launch)
                .chain(&handler.check)
                .chain(&handler.open)
            {
                args.expand(command)?;
            }
            helper::resolve_executable(&handler.launch.program, cwd)?;
            Ok(())
        };
        if let Some(reserve::Parked {
            pane,
            mut session,
            shell,
        }) = self.reserve.take()
        {
            let deadline = Instant::now() + timeout.min(Duration::from_millis(900));
            if pane.workspace_id == source.workspace_id
                && pane.tab_id != source.tab_id
                && reserve::ready_pid(&session) == Some(shell)
                && herdr.parked(&pane, shell, deadline).is_ok()
                && reserve::ready_pid(&session) == Some(shell)
            {
                let warm = (|| {
                    validate(&session, &pane.pane_id)?;
                    let pane = herdr.move_reserve(
                        &pane,
                        &source,
                        &handler.pane,
                        Instant::now() + timeout,
                    )?;
                    session.source = source.pane_id.clone();
                    self.panes.push(OwnedPane {
                        handler: id.into(),
                        reusable: handler.reuse,
                        pane,
                        session,
                        tainted: false,
                    });
                    self.panes
                        .last()
                        .context("missing editor pane registration")?
                        .launch(&herdr, handler, file, cwd, Some((&self.reserve, shell)))
                })();
                if warm.is_err() {
                    self.reserve.cancel();
                }
                return warm;
            }
            self.reserve.cancel();
        }
        let mut session = Session::new()?;
        if let Err(error) = validate(&session, "pending") {
            session.remove();
            return Err(error);
        }
        let pane = match herdr.split(
            &source,
            &handler.pane,
            cwd,
            &session,
            Instant::now() + timeout,
        ) {
            Ok(pane) => pane,
            Err(error) => {
                if !herdr::split_rejected(&error) {
                    self.uncertain_splits.insert(id.into());
                }
                session.remove();
                return Err(error);
            }
        };
        session.source = source.pane_id;
        self.panes.push(OwnedPane {
            handler: id.into(),
            reusable: handler.reuse,
            pane,
            session,
            tainted: false,
        });
        let editor = self
            .panes
            .last()
            .context("missing editor pane registration")?;
        editor.launch(&herdr, handler, file, cwd, None)
    }

    pub(super) fn count(&mut self) -> usize {
        if self.panes.is_empty() {
            return 0;
        }
        let Ok(herdr) = Herdr::detect() else { return 0 };
        let deadline = Instant::now() + REGISTRY_TIMEOUT;
        let mut live = 0;
        self.panes
            .retain(|pane| match pane.state(&herdr, deadline) {
                State::Gone => {
                    pane.session.remove();
                    false
                }
                State::Live => {
                    live += 1;
                    true
                }
                State::Uncertain => true,
            });
        live
    }

    pub(super) fn close_owned(&mut self) -> Result<()> {
        if self.panes.is_empty() {
            return Ok(());
        }
        let herdr = Herdr::detect()?;
        let deadline = Instant::now() + REGISTRY_TIMEOUT;
        let mut failures = 0;
        self.panes
            .retain(|pane| match pane.state(&herdr, deadline) {
                State::Gone => {
                    pane.session.remove();
                    false
                }
                State::Live if herdr.close(&pane.pane, deadline).is_ok() => {
                    pane.session.remove();
                    false
                }
                _ => {
                    failures += 1;
                    true
                }
            });
        ensure!(
            failures == 0,
            "Could not confirm or close {failures} editor pane(s); they were not retried"
        );
        Ok(())
    }
}

impl OwnedPane {
    fn args<'a>(&'a self, file: &'a Path, cwd: &'a Path) -> Args<'a> {
        Args {
            file,
            cwd,
            handler: &self.handler,
            pane: &self.pane.pane_id,
            source: &self.session.source,
            session: &self.session,
        }
    }

    fn verify(&self, herdr: &Herdr, deadline: Instant) -> Result<helper::Identity> {
        let identity = self
            .session
            .identity(deadline)
            .context("Editor helper is not responding")?;
        herdr.verify_editor(&self.pane, &identity, deadline)?;
        Ok(identity)
    }

    fn launch(
        &self,
        herdr: &Herdr,
        handler: &PaneHandler,
        file: &Path,
        cwd: &Path,
        warm: Option<(&reserve::Reserve, u32)>,
    ) -> Result<()> {
        let startup = Duration::from_millis(handler.execution.startup_timeout_ms);
        let timeout = Duration::from_millis(handler.execution.command_timeout_ms);
        let interval = Duration::from_millis(handler.execution.check_interval_ms);
        let deadline = Instant::now() + startup;
        let shell_deadline = step_deadline(deadline, timeout);
        let (shell, kind) = loop {
            match herdr.launch_shell(&self.pane, shell_deadline) {
                Ok(shell) => break shell,
                Err(error) if Instant::now() >= shell_deadline => return Err(error),
                Err(_) => thread::sleep(
                    interval.min(shell_deadline.saturating_duration_since(Instant::now())),
                ),
            }
        };
        if let Some((_, parked_shell)) = warm {
            ensure!(
                shell == parked_shell && reserve::ready_pid(&self.session) == Some(shell),
                "The editor reserve no longer owns the shell"
            );
        }
        let args = self.args(file, cwd);
        let argv = args.expand(&handler.launch)?;
        let program = helper::resolve_executable(&handler.launch.program, cwd)?;
        let checks = prepare_commands(&handler.check, &args)?;
        self.session
            .prepare(&self.pane.pane_id, shell, cwd, program, argv, deadline)?;
        let dispatch = match warm {
            Some((reserve, _)) => reserve.handoff(&self.session, &self.pane),
            None => herdr.launch(
                &self.pane,
                shell,
                kind,
                &self.session,
                step_deadline(deadline, timeout),
            ),
        };
        if let Err(error) = dispatch {
            // A late helper must not open a file after an unconfirmed dispatch.
            let _ = std::fs::remove_file(self.session.spec());
            return Err(error);
        }
        loop {
            let result = self
                .verify(herdr, step_deadline(deadline, timeout))
                .and_then(|_| {
                    for (command, argv) in &checks {
                        run_process(command, argv, cwd, step_deadline(deadline, timeout))?;
                    }
                    self.verify(herdr, step_deadline(deadline, timeout))
                        .map(|_| ())
                });
            match result {
                Ok(()) => return Ok(()),
                Err(error) if Instant::now() >= deadline => {
                    let _ = std::fs::remove_file(self.session.spec());
                    return Err(error.context("Editor startup readiness was not confirmed"));
                }
                Err(_) => {
                    thread::sleep(interval.min(deadline.saturating_duration_since(Instant::now())))
                }
            }
        }
    }

    fn open(
        &mut self,
        herdr: &Herdr,
        handler: &PaneHandler,
        file: &Path,
        cwd: &Path,
    ) -> Result<()> {
        ensure!(
            !self.tainted,
            "Editor received uncertain terminal input; close it manually or via the pane count before reopening"
        );
        let timeout = Duration::from_millis(handler.execution.command_timeout_ms);
        let args = self.args(file, cwd);
        let checks = prepare_commands(&handler.check, &args)?;
        let commands = prepare_commands(&handler.open, &args)?;
        for (command, argv) in checks {
            let deadline = Instant::now() + timeout;
            self.verify(herdr, deadline)?;
            run_process(command, &argv, cwd, deadline)
                .context("Editor did not pass its readiness check")?;
        }
        let mut terminal_sent = false;
        for (command, argv) in commands {
            let deadline = Instant::now() + timeout;
            let result = self
                .verify(herdr, deadline)
                .and_then(|identity| match command.kind {
                    ProgramKind::Process => run_process(command, &argv, cwd, deadline),
                    ProgramKind::PaneKeys | ProgramKind::PaneText => {
                        ensure!(
                            identity.terminal_ready,
                            "The editor has not claimed terminal input"
                        );
                        terminal_sent = true;
                        herdr.terminal_input(
                            &self.pane,
                            &identity,
                            command.kind == ProgramKind::PaneText,
                            &argv,
                            deadline,
                        )
                    }
                });
            if let Err(error) = result {
                self.tainted = terminal_sent;
                return Err(error);
            }
        }
        if terminal_sent {
            self.verify(herdr, Instant::now() + timeout)
                .map_err(|error| {
                    self.tainted = true;
                    error.context("Editor terminal input outcome is unconfirmed")
                })?;
        }
        if handler.pane.focus_on_open {
            herdr.focus(&self.pane, Instant::now() + timeout);
        }
        Ok(())
    }
}

fn step_deadline(deadline: Instant, timeout: Duration) -> Instant {
    deadline.min(Instant::now() + timeout)
}

fn prepare_commands<'a>(
    commands: &'a [Template],
    args: &Args<'_>,
) -> Result<Vec<(&'a Template, Vec<String>)>> {
    commands
        .iter()
        .map(|command| Ok((command, args.expand(command)?)))
        .collect()
}

fn run_process(template: &Template, argv: &[String], cwd: &Path, deadline: Instant) -> Result<()> {
    let executable = helper::resolve_executable(&template.program, cwd)?;
    let mut command = Command::new(executable);
    command.args(argv).current_dir(cwd);
    let (status, _) = helper::bounded(command, deadline)?;
    ensure!(
        status.success(),
        "Editor control command {} exited with {status}",
        template.program
    );
    Ok(())
}

struct Args<'a> {
    file: &'a Path,
    cwd: &'a Path,
    handler: &'a str,
    pane: &'a str,
    source: &'a str,
    session: &'a Session,
}

impl Args<'_> {
    fn expand(&self, command: &Template) -> Result<Vec<String>> {
        command
            .expand(|var| match var {
                Variable::File => self.file.to_str(),
                Variable::Filename => self.file.file_name()?.to_str(),
                Variable::Extension => self.file.extension().unwrap_or_default().to_str(),
                Variable::Directory => self.file.parent()?.to_str(),
                Variable::Cwd => self.cwd.to_str(),
                Variable::Handler => Some(self.handler),
                Variable::Pane => Some(self.pane),
                Variable::SourcePane => Some(self.source),
                Variable::Session => Some(&self.session.id),
                Variable::Endpoint => Some(&self.session.endpoint),
                Variable::SessionDir => self.session.dir.to_str(),
            })
            .map_err(anyhow::Error::msg)
    }
}

pub(super) fn run_pane_helper() -> Result<()> {
    helper::run()
}
