//! Narrow synchronous ports used by the runtime effect executor.
//!
//! Bridge and terminal input are already adapted to typed `RuntimeInput` by
//! the Tokio composition root. These ports cover the synchronous capabilities
//! that otherwise tend to leak filesystem, clipboard, and wall-clock access
//! into business handlers.

use std::{
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use super::{
    config::{self, Config},
    theme::{self, ThemeFile},
};
use e_tui::runtime::UiActionPorts;
use e_tui::{ClipboardPaste, PreviewContent, PreviewRequest, PromptImage};

static CLIPBOARD_IMAGE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub struct ProductionRuntimePorts {
    history: std::sync::Arc<std::sync::Mutex<crate::dsh::execution_history_store::HistoryRecorder>>,
    pub shell: crate::dsh::shell::ShellRunner,
    pub(super) paste_files: crate::composer_artifacts::ComposerArtifacts,
}

impl ProductionRuntimePorts {
    pub fn with_history(
        history: std::sync::Arc<
            std::sync::Mutex<crate::dsh::execution_history_store::HistoryRecorder>,
        >,
    ) -> Self {
        Self {
            history,
            shell: Default::default(),
            paste_files: Default::default(),
        }
    }
}

impl Default for ProductionRuntimePorts {
    fn default() -> Self {
        Self::with_history(std::sync::Arc::new(std::sync::Mutex::new(
            crate::dsh::execution_history_store::HistoryRecorder::new("e-dsh"),
        )))
    }
}

impl UiActionPorts for ProductionRuntimePorts {
    fn start_paste(&mut self, effect: e_tui::action::PasteEffect) -> Option<e_tui::EffectResult> {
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
        tokio::task::spawn_blocking(move || crate::dsh::path_completion::validate_links(&request))
            .await
            .unwrap_or_default()
    }
    async fn complete_paths(
        &mut self,
        request: &e_tui::path_completion::PathCompletionRequest,
    ) -> Vec<e_tui::path_completion::PathCandidate> {
        let request = request.clone();
        tokio::task::spawn_blocking(move || crate::dsh::path_completion::complete(&request))
            .await
            .unwrap_or_default()
    }
    fn query_history(
        &mut self,
        request: e_tui::execution_history::HistoryQueryRequest,
    ) -> impl Future<Output = Result<e_tui::execution_history::HistoryQueryResult, String>> + Send
    {
        let history = std::sync::Arc::clone(&self.history);
        async move {
            tokio::task::spawn_blocking(move || history.lock().unwrap().query(&request))
                .await
                .map_err(|error| format!("execution-history query worker failed: {error}"))?
        }
    }

    fn load_config(&mut self) -> Result<(Config, Vec<ThemeFile>), String> {
        let mut config = config::load();
        let themes = theme::load_themes(&config::themes_dir());
        config.resolved_theme = theme::resolve(&config.theme, &themes);
        Ok((config, themes))
    }

    fn persist_config(&mut self, config: &Config) -> Result<(), String> {
        config::save(config)
    }

    fn persist_session_id(&mut self, _: String) {}

    fn read_clipboard(&mut self) -> Result<ClipboardPaste, String> {
        let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
        if let Ok(image) = clipboard.get_image() {
            let data = encode_clipboard_png(image.width, image.height, image.bytes.as_ref())?;
            let sequence = CLIPBOARD_IMAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            return Ok(ClipboardPaste::Image(PromptImage {
                media_type: "image/png".into(),
                data,
                name: Some(format!("clipboard-{}-{sequence}.png", std::process::id())),
            }));
        }
        clipboard
            .get_text()
            .map(ClipboardPaste::Text)
            .map_err(|error| error.to_string())
    }

    fn write_clipboard(&mut self, text: String) -> Result<(), String> {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(text))
            .map_err(|error| error.to_string())
    }

    fn resolve_preview(
        &mut self,
        request: PreviewRequest,
    ) -> impl Future<Output = Result<PreviewContent, String>> + Send {
        crate::dsh::preview_resolver::resolve(request)
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

fn encode_clipboard_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "clipboard image dimensions overflow".to_owned())?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("clipboard image has invalid RGBA dimensions".into());
    }
    let width = u32::try_from(width).map_err(|_| "clipboard image width is too large")?;
    let height = u32::try_from(height).map_err(|_| "clipboard image height is too large")?;
    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| format!("encode clipboard image: {error}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|error| format!("encode clipboard image: {error}"))?;
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_rgba_encodes_as_png() {
        let encoded = encode_clipboard_png(1, 1, &[0, 255, 0, 255]).unwrap();
        assert_eq!(&encoded[..8], b"\x89PNG\r\n\x1a\n");
        assert!(encode_clipboard_png(1, 1, &[0; 3]).is_err());
    }
}
