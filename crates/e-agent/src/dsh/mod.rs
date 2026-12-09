use anyhow::{bail, Context};
use e_server::composition::dsh::protocol::MAX_WIRE_FRAME_BYTES;

pub mod execution_history_store;
pub mod path_completion;
pub mod preview_resolver;
#[cfg(test)]
pub mod runtime_ports;
#[cfg(test)]
pub mod theme;
pub mod tips;
use e_agent::dsh_config as config;

pub(crate) const DEFAULT_URL: &str = "ws://127.0.0.1:3080/dsh-tui";

#[derive(Debug, PartialEq, Eq)]
enum Maintenance {
    Setup,
    Clean,
}

fn parse_maintenance(mut args: impl Iterator<Item = String>) -> anyhow::Result<Maintenance> {
    let command = args
        .next()
        .context("expected `e dsh setup` or `e dsh clean`")?;
    let action = match command.as_str() {
        "setup" => Maintenance::Setup,
        "clean" => Maintenance::Clean,
        _ => bail!("Unknown maintenance command `{command}`. Use `e dsh setup` or `e dsh clean`."),
    };
    if args.next().is_some() {
        bail!("`e dsh {command}` takes no arguments");
    }
    Ok(action)
}

pub(crate) fn entry(args: Vec<String>) -> anyhow::Result<()> {
    match parse_maintenance(args.into_iter())? {
        Maintenance::Setup => run_setup(),
        Maintenance::Clean => run_clean(),
    }
}

pub(crate) fn parse_url(args: Vec<String>) -> anyhow::Result<String> {
    let value = match args.as_slice() {
        [] => DEFAULT_URL,
        [url] => url,
        [flag, url] if flag == "--url" => url,
        _ => bail!("expected `--url <ws-url>`; native session selectors are not supported"),
    };
    if !matches!(
        url::Url::parse(value)
            .map(|url| url.scheme().to_owned())
            .as_deref(),
        Ok("ws" | "wss")
    ) {
        bail!("DSH requires a valid WebSocket URL");
    }
    Ok(value.to_owned())
}

fn run_setup() -> anyhow::Result<()> {
    let home = e_server::composition::dsh::launcher::dsh_home();
    e_server::composition::dsh::setup::run_setup(&home).map_err(|error| anyhow::anyhow!("{error}"))
}

fn run_clean() -> anyhow::Result<()> {
    let home = e_server::composition::dsh::launcher::dsh_home();
    let path = e_server::composition::dsh::launcher::lock_path(&home);
    match e_server::composition::dsh::launcher::clean(&home)? {
        e_server::composition::dsh::launcher::CleanOutcome::NothingToClean => {
            println!("Nothing to clean.")
        }
        e_server::composition::dsh::launcher::CleanOutcome::RemovedStaleLock { pid } => match pid {
            Some(pid) => println!(
                "Removed stale lock for managed DSH process {pid}: {}",
                path.display()
            ),
            None => println!("Removed stale lock: {}", path.display()),
        },
        e_server::composition::dsh::launcher::CleanOutcome::StoppedManagedService { pid } => {
            println!(
                "Stopped managed DSH process {pid} and removed lock: {}",
                path.display()
            )
        }
    }
    Ok(())
}

pub(super) fn wire_frame_limit(legacy_megabytes: Option<&str>) -> usize {
    legacy_megabytes
        .and_then(|value| value.parse::<usize>().ok())
        .and_then(|mb| mb.checked_mul(1024 * 1024))
        .filter(|bytes| *bytes >= MAX_WIRE_FRAME_BYTES)
        .unwrap_or(MAX_WIRE_FRAME_BYTES)
}

#[cfg(test)]
use self::runtime_ports::ProductionRuntimePorts;
#[cfg(test)]
use e_tui::{
    runtime::{
        animation_interval, execute_ui_actions, inbound_budget_remaining, DirtyReason,
        FrameScheduler,
    },
    EffectResult,
};
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_port::CommandPort;
    use e_tui::runtime::{ports::ScriptedUiActionPorts, RuntimeState};
    use e_tui::UiAction;

    #[test]
    fn shutdown_confirmation_uses_the_explicit_language_catalog() {
        assert_eq!(
            e_tui::i18n::tr(e_tui::Language::English, "dsh.server_closed"),
            "The DSH server has been closed."
        );
        assert_eq!(
            e_tui::i18n::tr(e_tui::Language::SimplifiedChinese, "dsh.server_closed"),
            "DSH 服务器已关闭。"
        );
    }

    fn args<'a>(items: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
        items.iter().map(|s| s.to_string())
    }

    #[test]
    fn cli_separates_maintenance_and_rejects_native_resume() {
        assert_eq!(
            parse_maintenance(args(&["setup"])).unwrap(),
            Maintenance::Setup
        );
        assert_eq!(
            parse_maintenance(args(&["clean"])).unwrap(),
            Maintenance::Clean
        );
        assert_eq!(parse_url(vec![]).unwrap(), DEFAULT_URL);
        assert_eq!(
            parse_url(args(&["ws://host/dsh-tui"]).collect()).unwrap(),
            "ws://host/dsh-tui"
        );
        assert!(parse_url(args(&["ws://host/dsh-tui", "sess-1"]).collect()).is_err());
    }

    #[test]
    fn cli_rejects_install_and_maintenance_command_arguments() {
        let install = parse_maintenance(args(&["install"]))
            .unwrap_err()
            .to_string();
        assert!(install.contains("`e dsh setup`"), "{install}");
        assert!(install.contains("install"));

        let extra = parse_maintenance(args(&["setup", "extra"]))
            .unwrap_err()
            .to_string();
        assert!(extra.contains("`e dsh setup`"));
        assert!(extra.contains("no arguments"));

        let extra = parse_maintenance(args(&["clean", "extra"]))
            .unwrap_err()
            .to_string();
        assert!(extra.contains("`e dsh clean`"));
        assert!(extra.contains("no arguments"));
    }

    #[test]
    fn normal_frames_are_bounded_and_legacy_growth_is_explicit() {
        assert_eq!(wire_frame_limit(None), MAX_WIRE_FRAME_BYTES);
        assert_eq!(wire_frame_limit(Some("64")), 64 * 1024 * 1024);
        assert_eq!(wire_frame_limit(Some("1")), MAX_WIRE_FRAME_BYTES);
        assert_eq!(wire_frame_limit(Some("not-a-number")), MAX_WIRE_FRAME_BYTES);
    }

    #[tokio::test]
    async fn preview_executor_returns_owned_completion_without_ui_state() {
        let now = Instant::now();
        let mut ports = ProductionRuntimePorts::default();
        let (transport, _receiver) = tokio::sync::mpsc::channel(1);
        let mut scheduler = FrameScheduler::new(now);
        let request = e_tui::PreviewRequest {
            request_id: e_tui::PreviewRequestId(7),
            key: e_tui::PreviewKey("unsupported:test".into()),
            revision: e_tui::PreviewRevision(3),
        };
        let mut agent = CommandPort::new(transport);
        let execution = execute_ui_actions(
            vec![UiAction::ResolvePreview(request.clone())],
            &mut agent,
            &mut scheduler,
            &mut ports,
        )
        .await;
        assert!(matches!(
            execution.completed.as_slice(),
            [EffectResult::PreviewResolved { request_id, key, revision, result: Err(error) }]
                if *request_id == request.request_id
                    && *key == request.key
                    && *revision == request.revision
                    && error.contains("unsupported")
        ));
    }

    #[tokio::test]
    async fn clipboard_executor_reports_scripted_success_and_failure() {
        let now = Instant::now();
        let (transport, _receiver) = tokio::sync::mpsc::channel(1);
        let mut scheduler = FrameScheduler::new(now);
        let mut ports = ScriptedUiActionPorts::successful(now);
        ports.clipboard_read_result = Ok(e_tui::ClipboardPaste::Text("clipboard text".into()));
        let mut agent = CommandPort::new(transport);
        let read = execute_ui_actions(
            vec![UiAction::ReadClipboard],
            &mut agent,
            &mut scheduler,
            &mut ports,
        )
        .await;
        assert_eq!(ports.clipboard_reads, 1);
        assert!(matches!(
            read.completed.as_slice(),
            [EffectResult::ClipboardRead(Ok(e_tui::ClipboardPaste::Text(text)))]
                if text == "clipboard text"
        ));

        let success = execute_ui_actions(
            vec![UiAction::WriteClipboard("one\ntwo".into())],
            &mut agent,
            &mut scheduler,
            &mut ports,
        )
        .await;
        assert_eq!(ports.clipboard_writes, ["one\ntwo"]);
        assert!(matches!(
            success.completed.as_slice(),
            [EffectResult::ClipboardWritten {
                lines: 2,
                preview,
                truncated: true,
            }] if preview == "one tw"
        ));

        ports.clipboard_result = Err("denied".into());
        let failure = execute_ui_actions(
            vec![UiAction::WriteClipboard("blocked".into())],
            &mut agent,
            &mut scheduler,
            &mut ports,
        )
        .await;
        assert_eq!(ports.clipboard_writes, ["one\ntwo", "blocked"]);
        assert!(matches!(
            failure.completed.as_slice(),
            [EffectResult::ClipboardFailed(error)] if error == "denied"
        ));
    }

    #[test]
    fn scheduler_is_idle_after_due_frame_completes() {
        let now = Instant::now();
        let mut scheduler = FrameScheduler::new(now);
        assert_eq!(scheduler.take_due(now), Some(now));
        scheduler.complete(now);
        assert_eq!(scheduler.deadline(), None);
    }

    #[test]
    fn interactive_request_preempts_content_deadline() {
        let now = Instant::now();
        let mut scheduler = FrameScheduler::new(now);
        scheduler.take_due(now);
        scheduler.complete(now);
        scheduler.request(DirtyReason::Content, now + Duration::from_millis(1));
        assert_eq!(
            scheduler.deadline(),
            Some(now + e_tui::runtime::CONTENT_FRAME_INTERVAL)
        );
        scheduler.request(DirtyReason::Interactive, now + Duration::from_millis(2));
        assert_eq!(
            scheduler.deadline(),
            Some(now + e_tui::runtime::INTERACTIVE_FRAME_INTERVAL)
        );
    }

    #[test]
    fn selection_drag_burst_coalesces_at_one_interactive_deadline() {
        let now = Instant::now();
        let mut scheduler = FrameScheduler::new(now);
        scheduler.take_due(now);
        scheduler.complete(now);
        for millis in 1..10 {
            let _event = e_tui::PointerEvent::PrimaryDrag {
                column: millis,
                row: 1,
            };
            // Terminal pointer input uses the same interactive request made by
            // the production select branch before route application.
            scheduler.request(
                DirtyReason::Interactive,
                now + Duration::from_millis(u64::from(millis)),
            );
        }
        assert_eq!(
            scheduler.deadline(),
            Some(now + e_tui::runtime::INTERACTIVE_FRAME_INTERVAL)
        );
    }

    #[test]
    fn inbound_batch_stops_on_count_or_time_budget() {
        assert!(inbound_budget_remaining(1, Duration::ZERO));
        assert!(!inbound_budget_remaining(
            e_tui::runtime::INBOUND_BATCH_LIMIT,
            Duration::ZERO
        ));
        assert!(!inbound_budget_remaining(
            1,
            e_tui::runtime::INBOUND_BATCH_BUDGET
        ));
    }

    #[test]
    fn earliest_animation_deadline_keeps_reveal_and_spinner_independent() {
        use ratatui::text::Line;

        let now = Instant::now();
        let spinner = now + Duration::from_millis(120);
        let mut state = RuntimeState::default();
        state.config.message_chars_per_second = e_tui::config::RevealRate::new(16).unwrap();
        state.config.preview_lines_per_second = e_tui::config::RevealRate::new(32).unwrap();
        let mut transcript = e_tui::reveal::RevealTrack::default();
        transcript.reconcile(
            e_tui::reveal::RevealSignature::from_lines(&[Line::from("abc")]),
            true,
            now,
            16,
        );
        state.render.transcript_reveals.insert(
            e_tui::display::DisplayId::correlated("assistant", "deadline"),
            transcript,
        );
        let mut preview = e_tui::reveal::LineRevealTrack::default();
        preview.reconcile(&[Line::from("a"), Line::from("b")], now, 32);
        state.preview.reveal = Some(preview);

        let first_fade = now + Duration::from_millis(16);
        assert_eq!(state.reveal_deadline(), Some(first_fade));
        assert_eq!(
            e_tui::reveal::earliest_deadline(Some(spinner), state.reveal_deadline()),
            Some(first_fade)
        );
        assert!(state.tick_reveals(first_fade));
        let preview_due = now + e_tui::reveal::reveal_interval(32);
        assert_eq!(state.reveal_deadline(), Some(preview_due));
        assert!(state.tick_reveals(preview_due));
        assert_eq!(
            state
                .render
                .transcript_reveals
                .values()
                .next()
                .map(e_tui::reveal::RevealTrack::revealed),
            Some(1),
            "16/s transcript lane is not due at the 32/s Preview deadline"
        );
        assert_eq!(
            state
                .preview
                .reveal
                .as_ref()
                .map(e_tui::reveal::LineRevealTrack::revealed),
            Some(2)
        );
    }

    #[test]
    fn animation_interval_honors_config_with_safe_floor() {
        let mut state = RuntimeState::default();
        state.config.spinner_frame_ms = 120;
        assert_eq!(
            animation_interval(state.config.spinner_frame_ms),
            Duration::from_millis(120)
        );
        state.config.spinner_frame_ms = 0;
        assert_eq!(
            animation_interval(state.config.spinner_frame_ms),
            e_tui::runtime::MIN_ANIMATION_INTERVAL
        );
    }
}
