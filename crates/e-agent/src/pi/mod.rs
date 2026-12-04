pub mod config;
pub mod effects;
pub mod execution_history_store;
pub mod herdr;
pub mod path_completion;
pub mod shell;
pub mod tips;

mod platform_input;
mod startup_model;
mod workspace_runner;
use workspace_runner::run_frontend;

#[cfg(test)]
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use self::herdr::{Reporter as HerdrReporter, Status as HerdrStatus};
use anyhow::{bail, Context};
#[cfg(test)]
use e_pi::{
    adapter::AUTH_REFRESH_COMMAND, auth::AuthAction, protocol::RpcCommand,
    session_worker::route_auth_action,
};
use e_pi::{
    process::{PiLaunchOptions, ProjectTrust},
    session_worker::{SessionWorker, SessionWorkerEvent},
};
use e_tui::runtime::sessions::SessionWorkspace;
use e_tui::runtime::{
    animation_active, animation_interval, execute_ui_actions, route_terminal_event, tick_spinners,
    wait_for_deadline, DirtyReason, FrameScheduler, ProductionTerminalEvents, RuntimeController,
    RuntimeState, RuntimeUiState, TerminalEventPort, TerminalFocus, TerminalLifecyclePort,
    TerminalOwner, TerminalUiState, UiActionPorts,
};
use e_tui::{ui::TerminalSize, Config, EffectResult, PreviewContent, PreviewRequest, ThemeFile};

#[cfg(test)]
fn parse_cli_from(args: impl Iterator<Item = String>) -> anyhow::Result<PiLaunchOptions> {
    parse_cli_at(args, std::env::current_dir()?)
}

fn parse_cli_at(
    mut args: impl Iterator<Item = String>,
    cwd: PathBuf,
) -> anyhow::Result<PiLaunchOptions> {
    let mut launch = PiLaunchOptions::for_cwd(cwd);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--cwd" => {
                launch.cwd = PathBuf::from(args.next().context("--cwd requires a directory")?)
            }
            "--approve" => launch.trust = ProjectTrust::Approve,
            "--no-approve" => launch.trust = ProjectTrust::Reject,
            "--pi" => launch.executable = args.next().context("--pi requires an executable")?,
            other => bail!("unsupported Pi argument `{other}`; see e --help"),
        }
    }
    Ok(launch)
}

struct AppRuntimePorts {
    frontend: e_tui::FrontendKind,
    history: Arc<std::sync::Mutex<HistoryRecorder>>,
    shell: self::shell::ShellRunner,
    paste_files: crate::composer_artifacts::ComposerArtifacts,
}

enum HistoryRecorder {
    Pi(self::execution_history_store::HistoryRecorder),
    Dsh(crate::dsh::execution_history_store::HistoryRecorder),
    Unavailable,
}

impl HistoryRecorder {
    fn project(&mut self, event: &mut e_runtime::AgentEvent) -> Option<String> {
        let mut projected = e_tui::AgentEvent::from(event.clone());
        let result = match self {
            Self::Pi(recorder) => {
                let result = recorder.observe(&projected);
                recorder.enrich_resume(&mut projected);
                result
            }
            Self::Dsh(recorder) => {
                let result = recorder.observe(&projected);
                recorder.enrich_resume(&mut projected);
                result
            }
            Self::Unavailable => return None,
        };
        if let e_tui::AgentEvent::Timeline(timeline) = projected {
            *event = e_runtime::AgentEvent::Timeline(timeline);
        }
        result.err()
    }

    fn query(
        &self,
        request: &e_tui::execution_history::HistoryQueryRequest,
    ) -> Result<e_tui::execution_history::HistoryQueryResult, String> {
        match self {
            Self::Pi(recorder) => recorder.query(request),
            Self::Dsh(recorder) => recorder.query(request),
            Self::Unavailable => Err("Execution history is unavailable for this backend".into()),
        }
    }

    fn shutdown(&mut self) -> Result<(), String> {
        match self {
            Self::Pi(recorder) => recorder.shutdown(),
            Self::Dsh(recorder) => recorder.shutdown(),
            Self::Unavailable => Ok(()),
        }
    }
}

impl AppRuntimePorts {
    fn set_frontend(
        &mut self,
        frontend: e_tui::FrontendKind,
        state: &mut RuntimeState,
    ) -> anyhow::Result<()> {
        use e_tui::FrontendKind::*;
        self.frontend = frontend;
        state.tips = Default::default();
        let (tips, history) = match frontend {
            Pi => (
                crate::pi::tips::definitions(),
                HistoryRecorder::Pi(self::execution_history_store::HistoryRecorder::new("e-pi")),
            ),
            Dsh => (
                crate::dsh::tips::definitions(),
                HistoryRecorder::Dsh(crate::dsh::execution_history_store::HistoryRecorder::new(
                    "e-dsh",
                )),
            ),
            Codex | Antigravity => (Vec::new(), HistoryRecorder::Unavailable),
        };
        state.tips.register_tips(tips)?;
        self.history = Arc::new(std::sync::Mutex::new(history));
        Ok(())
    }
}

impl UiActionPorts for AppRuntimePorts {
    async fn save_temp_paste(&mut self, text: String) -> Result<String, String> {
        crate::composer_artifacts::save_temp_paste(text).await
    }
    fn start_paste(&mut self, effect: e_tui::action::PasteEffect) -> Option<EffectResult> {
        self.paste_files.start(effect)
    }
    fn start_shell(&mut self, request: e_tui::shell::ShellRequest) -> Result<(), String> {
        self.shell.start(request)
    }
    fn cancel_shell(&mut self, id: &e_tui::display::DisplayId) {
        self.shell.cancel(id);
    }
    async fn validate_links(
        &mut self,
        request: &e_tui::link_copy::LinkValidationRequest,
    ) -> Vec<e_tui::link_copy::CandidateGroupValidation> {
        let request = request.clone();
        let dsh = self.frontend == e_tui::FrontendKind::Dsh;
        tokio::task::spawn_blocking(move || {
            if dsh {
                crate::dsh::path_completion::validate_links(&request)
            } else {
                self::path_completion::validate_links(&request)
            }
        })
        .await
        .unwrap_or_default()
    }
    async fn complete_paths(
        &mut self,
        request: &e_tui::path_completion::PathCompletionRequest,
    ) -> Vec<e_tui::path_completion::PathCandidate> {
        let request = request.clone();
        let dsh = self.frontend == e_tui::FrontendKind::Dsh;
        tokio::task::spawn_blocking(move || {
            if dsh {
                crate::dsh::path_completion::complete(&request)
            } else {
                self::path_completion::complete(&request)
            }
        })
        .await
        .unwrap_or_default()
    }
    fn query_history(
        &mut self,
        request: e_tui::execution_history::HistoryQueryRequest,
    ) -> impl std::future::Future<
        Output = Result<e_tui::execution_history::HistoryQueryResult, String>,
    > + Send {
        let history = Arc::clone(&self.history);
        async move {
            tokio::task::spawn_blocking(move || history.lock().unwrap().query(&request))
                .await
                .map_err(|error| format!("execution-history query worker failed: {error}"))?
        }
    }

    fn load_config(&mut self) -> Result<(Config, Vec<ThemeFile>), String> {
        let mut config = self::config::load();
        let themes = self::effects::load_themes(&self::config::themes_dir());
        config.resolved_theme = e_tui::theme::resolve(&config.theme, &themes);
        Ok((config, themes))
    }

    fn persist_config(&mut self, config: &Config) -> Result<(), String> {
        if self.frontend == e_tui::FrontendKind::Dsh {
            e_agent::dsh_config::save(config)
        } else {
            self::config::save(config)
        }
    }

    fn persist_session_id(&mut self, _: String) {}

    fn read_clipboard(&mut self) -> Result<e_tui::ClipboardPaste, String> {
        self::effects::read_clipboard()
    }

    fn write_clipboard(&mut self, text: String) -> Result<(), String> {
        self::effects::write_clipboard(text)
    }

    fn resolve_preview(
        &mut self,
        request: PreviewRequest,
    ) -> impl std::future::Future<Output = Result<PreviewContent, String>> + Send {
        let dsh = self.frontend == e_tui::FrontendKind::Dsh;
        async move {
            if dsh {
                crate::dsh::preview_resolver::resolve(request).await
            } else {
                self::effects::resolve_preview(request).await
            }
        }
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Clone)]
struct LaunchOptions {
    pi: PiLaunchOptions,
    native: Option<crate::backends::NativeLaunch>,
    dsh_url: String,
}

pub(crate) enum Launch {
    Workspace,
    Scratch,
    Resume(e_agent::storage::ConversationId),
}

pub(crate) async fn entry(
    backend_override: Option<e_runtime::BackendId>,
    args: Vec<String>,
    state_dir: Option<PathBuf>,
    launch: Launch,
) -> anyhow::Result<()> {
    use e_agent::storage::Store;
    let store = Store::open(state_dir.clone()).await?;
    let (cwd, resume, scratch) = match launch {
        Launch::Workspace => (std::env::current_dir()?, None, None),
        Launch::Scratch => {
            let cwd = store
                .create_scratch_workspace()
                .await
                .context("Create scratch workspace")?;
            (cwd.clone(), None, Some(cwd))
        }
        Launch::Resume(id) => (PathBuf::new(), Some(id), None),
    };
    let result = open_frontend(
        backend_override,
        args,
        cwd,
        resume,
        &store,
        state_dir.as_deref(),
    )
    .await;
    let cleanup = match scratch {
        Some(path) => store
            .clean_scratch_workspace(path)
            .await
            .context("Clean scratch workspace"),
        None => Ok(()),
    };
    result.and(cleanup)
}

async fn open_frontend(
    backend_override: Option<e_runtime::BackendId>,
    args: Vec<String>,
    cwd: PathBuf,
    resume: Option<e_agent::storage::ConversationId>,
    store: &e_agent::storage::Store,
    state_dir: Option<&std::path::Path>,
) -> anyhow::Result<()> {
    use e_runtime::BackendId;
    let backend = backend_override.unwrap_or(BackendId::Pi);
    let required_backend = backend_override.or_else(|| match args.as_slice() {
        [] => None,
        [flag, _] if flag == "--cwd" => None,
        _ => Some(backend),
    });
    let mut options = LaunchOptions {
        pi: PiLaunchOptions::for_cwd(cwd.clone()),
        native: None,
        dsh_url: crate::dsh::DEFAULT_URL.into(),
    };
    if resume.is_none() {
        match backend {
            BackendId::Pi => options.pi = parse_cli_at(args.into_iter(), cwd)?,
            BackendId::Dsh => options.dsh_url = crate::dsh::parse_url(args)?,
            _ => {
                let native = crate::backends::NativeLaunch::parse(backend, args, cwd)?;
                options.pi.cwd = native.cwd.clone();
                options.native = Some(native);
            }
        }
    }
    let config = config::load();
    let preferred = if resume.is_none() {
        startup_model::choose(store, &config, required_backend).await?
    } else {
        None
    };
    let mut local = crate::local_conversation::LocalConversation::open(
        store,
        resume,
        options.pi.cwd.clone(),
        backend,
    )
    .await?;
    if let Some(preferred) = preferred {
        local.set_startup_model(preferred);
    }
    options.pi.cwd = local.cwd.clone();
    run_frontend(options, local, store.clone(), config, state_dir).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args<'a>(items: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
        items.iter().map(|item| (*item).to_owned())
    }

    #[test]
    fn cli_defaults_to_native_trust_and_current_directory() {
        let cli = parse_cli_from(args(&[])).unwrap();
        assert_eq!(cli.trust, ProjectTrust::Native);
        assert!(cli.session.is_none());
    }

    #[tokio::test]
    async fn auth_refresh_control_uses_correlated_json_arguments() {
        let (rpc, mut commands) = tokio::sync::mpsc::channel(1);
        let mut pending = VecDeque::new();
        route_auth_action(
            AuthAction::RefreshRuntime {
                flow_id: "flow-1".into(),
                provider: "provider with spaces".into(),
            },
            &rpc,
            &mut pending,
        )
        .await
        .unwrap();
        let RpcCommand::Prompt { message, .. } = commands.recv().await.unwrap() else {
            panic!("expected refresh prompt")
        };
        let payload = message
            .strip_prefix(&format!("/{AUTH_REFRESH_COMMAND} "))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(payload).unwrap(),
            serde_json::json!({
                "flowId": "flow-1",
                "provider": "provider with spaces",
            })
        );
        assert!(pending.is_empty());
    }

    #[test]
    fn cli_accepts_cwd_and_trust_but_rejects_native_sessions() {
        let cli = parse_cli_from(args(&["--cwd", "project", "--approve"])).unwrap();
        assert_eq!(cli.cwd, PathBuf::from("project"));
        assert!(parse_cli_from(args(&["--session", "one.jsonl"])).is_err());
        assert!(parse_cli_from(args(&["one.jsonl"])).is_err());
        assert_eq!(cli.trust, ProjectTrust::Approve);
    }
}
