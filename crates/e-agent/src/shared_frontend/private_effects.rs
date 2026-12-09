use std::{path::Path, time::Instant};

use e_tui::{
    file_links::FileOpenerAction,
    input::InputState,
    link_copy::{CandidateGroupValidation, LinkValidationRequest},
    path_completion::{PathCandidate, PathCompletionRequest},
    runtime::UiActionPorts,
    ClipboardPaste, Config, FrontendKind, PreviewContent, PreviewRequest, ThemeFile,
};

use crate::{
    dsh,
    file_opener::{Opened, Request, Worker},
    pi::{config, effects, path_completion},
};

pub(super) struct PrivatePorts(pub(super) FrontendKind);

pub(super) fn load_config() -> (Config, Vec<ThemeFile>) {
    let mut config = config::load_shared();
    let themes = effects::load_themes(&config::themes_dir());
    config.resolved_theme = e_tui::theme::resolve(&config.theme, &themes);
    (config, themes)
}

pub(super) fn refresh_input_config(input: &mut InputState, config: &Config) {
    input.language = config.language;
    input.key_mapping = config.key_mapping.clone();
    input.paste_placeholder_chars = config.paste_placeholder_chars;
    input.history_limit = config.history_limit.max(1);
}

impl UiActionPorts for PrivatePorts {
    async fn save_temp_paste(&mut self, text: String) -> Result<String, String> {
        crate::composer_artifacts::save_temp_paste(text).await
    }

    async fn validate_links(
        &mut self,
        request: &LinkValidationRequest,
    ) -> Vec<CandidateGroupValidation> {
        let validate = if self.0 == FrontendKind::Dsh {
            dsh::path_completion::validate_links
        } else {
            path_completion::validate_links
        };
        let request = request.clone();
        tokio::task::spawn_blocking(move || validate(&request))
            .await
            .unwrap_or_default()
    }

    async fn complete_paths(&mut self, request: &PathCompletionRequest) -> Vec<PathCandidate> {
        let complete = if self.0 == FrontendKind::Dsh {
            dsh::path_completion::complete
        } else {
            path_completion::complete
        };
        let request = request.clone();
        tokio::task::spawn_blocking(move || complete(&request))
            .await
            .unwrap_or_default()
    }

    async fn resolve_preview(&mut self, request: PreviewRequest) -> Result<PreviewContent, String> {
        if self.0 == FrontendKind::Dsh {
            dsh::preview_resolver::resolve(request).await
        } else {
            effects::resolve_preview(request).await
        }
    }

    fn load_config(&mut self) -> Result<(Config, Vec<ThemeFile>), String> {
        Ok(load_config())
    }

    fn persist_config(&mut self, config: &Config) -> Result<(), String> {
        config::save(config, self.0)
    }

    fn persist_session_id(&mut self, _: String) {}

    fn read_clipboard(&mut self) -> Result<ClipboardPaste, String> {
        // Shared prompt admission currently accepts only text.
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .map(ClipboardPaste::Text)
            .map_err(|error| error.to_string())
    }

    fn write_clipboard(&mut self, text: String) -> Result<(), String> {
        effects::write_clipboard(text)
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Default)]
pub(super) struct FileOpener {
    worker: Option<Worker>,
    pending: bool,
}

impl FileOpener {
    pub(super) fn open(
        &mut self,
        action: FileOpenerAction,
        config: &Config,
        workspace: &Path,
    ) -> Result<(), String> {
        let FileOpenerAction::Open { destination, cwd } = action else {
            return Err("Closing managed editor panes from shared sessions is unavailable".into());
        };
        if self.pending {
            return Err("File opener is busy; try again shortly".into());
        }
        if self.worker.is_none() {
            self.worker =
                Some(Worker::start().map_err(|error| format!("Start file opener: {error}"))?);
        }
        let request = Request::Open {
            destination,
            cwd: if cwd.is_empty() {
                workspace.to_owned()
            } else {
                cwd.into()
            },
            config: config.file_opener.clone(),
        };
        if !self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.request(request))
        {
            self.worker = None;
            return Err("File opener worker is unavailable".into());
        }
        self.pending = true;
        Ok(())
    }

    pub(super) async fn finish(&mut self) -> Result<(), String> {
        let Some(worker) = self.worker.as_mut().filter(|_| self.pending) else {
            return std::future::pending().await;
        };
        let completion = worker.next().await;
        self.pending = false;
        match completion {
            Some(completion) => match completion.result {
                Ok(Opened::Done) => Ok(()),
                Ok(Opened::ChooseEditor(_)) => Err("Set file_opener.preferred_editor in config.toml, /reload, then reopen the link".into()),
                Err(error) => Err(format!("File opener: {error:#}")),
            },
            None => {
                self.worker = None;
                Err("File opener worker stopped".into())
            }
        }
    }
}
