use super::*;
use crate::resume::FrontendPresence;
use std::time::{Instant, SystemTime};
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn render_resume_page(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    page: &mut ResumePage,
    viewport: &mut crate::input_page::ViewportState,
    theme: &Theme,
    config: &crate::Config,
) {
    let language = config.language;
    let application = page.is_application();
    let regions = input_page_shell(frame, area, theme);
    page.paging.visible_rows = regions.body.height as usize;
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("❯ ", Style::default().fg(theme.input.hint.fg)),
            Span::styled("/resume", Style::default().fg(theme.fg)),
            Span::styled(
                format!(
                    "  {}  ",
                    crate::i18n::tr(
                        language,
                        if application {
                            "input_page.resume.application_title"
                        } else {
                            "input_page.resume.title"
                        }
                    )
                ),
                Style::default().fg(theme.dim),
            ),
            Span::styled("> ", Style::default().fg(theme.dim)),
            Span::styled(page.query.clone(), Style::default().fg(theme.fg)),
            Span::styled("█", Style::default().fg(theme.user)),
        ])),
        regions.header,
    );

    let filtered = page.tree_rows();
    viewport.ensure_visible(page.sel, regions.body.height as usize, filtered.len());
    let width = regions.body.width as usize;
    let mut rows = Vec::new();
    let now = SystemTime::now();
    let frame_time = Instant::now();
    page.age_refresh = None;
    for (filtered_index, row) in filtered
        .iter()
        .enumerate()
        .skip(viewport.start)
        .take(regions.body.height as usize)
    {
        let session = &page.sessions[row.index];
        let focused = filtered_index == page.sel;
        let title = if session.title.is_empty() && page.titles_pending {
            crate::i18n::tr(language, "input_page.resume.title_loading")
        } else if session.title.is_empty() {
            let unnamed = crate::i18n::tr(language, "input_page.resume.unnamed");
            if application {
                let short_id = session.id.get(..8).unwrap_or(&session.id);
                format!("{unnamed} {short_id}")
            } else {
                unnamed
            }
        } else {
            session.title.clone()
        };
        let title = if application && session.live {
            format!(
                "{} {title}",
                crate::i18n::tr(language, "input_page.resume.current")
            )
        } else {
            format!(
                "{}{title}{}",
                row.prefix,
                if page.parents.contains_key(&session.id) {
                    " (fork)"
                } else {
                    ""
                }
            )
        };
        let age = session.modified_at.map(|modified| {
            let (label, refresh_in) = crate::resume::relative_age(modified, now);
            page.age_refresh = crate::reveal::earliest_deadline(
                page.age_refresh,
                frame_time.checked_add(refresh_in),
            );
            label
        });
        let details = page.application_details(&session.id);
        let mut line = render_resume_row(
            &title,
            details.map(|row| row.workspace.as_str()),
            session.title.is_empty(),
            age.as_deref(),
            focused,
            width.saturating_sub(usize::from(application)),
            theme,
        );
        if application && width > 0 {
            line.spans
                .push(presence_span(details.and_then(|row| row.presence), theme));
        }
        rows.push(line);
    }
    if filtered.is_empty() {
        let key = if page.search_pending() {
            "input_page.resume.loading"
        } else {
            "input_page.resume.no_matches"
        };
        rows.push(Line::from(Span::styled(
            crate::i18n::tr(language, key),
            Style::default().fg(theme.dim),
        )));
    }
    frame.render_widget(Paragraph::new(rows), regions.body);
    let footer = if page.search_pending() {
        Line::from(crate::i18n::tr(language, "input_page.resume.loading"))
    } else if let Some(diagnostic) = &page.paging.diagnostic {
        Line::from(diagnostic.clone())
    } else {
        Line::from(page_key_hints(config, KeyScope::PageResume))
    };
    frame.render_widget(
        Paragraph::new(footer).style(Style::default().fg(theme.dim)),
        regions.footer,
    );
}

fn presence_span(presence: Option<FrontendPresence>, theme: &Theme) -> Span<'static> {
    let color = match presence {
        Some(FrontendPresence::Controller) => theme.working_status.success.fg,
        Some(FrontendPresence::ObserversOnly) => theme.working_status.running.fg,
        Some(FrontendPresence::Unattached) => theme.activity.label.fg,
        None => return Span::raw(" "),
    };
    Span::styled("▪", Style::default().fg(color))
}

fn render_resume_row(
    title: &str,
    workspace: Option<&str>,
    reserve_full_title: bool,
    age: Option<&str>,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if workspace.is_some() && focused && width == 1 {
        "›".into()
    } else {
        trim_to_width(if focused { "› " } else { "  " }, width.min(2))
    };
    let available = width.saturating_sub(UnicodeWidthStr::width(marker.as_str()));
    let full_title_width = UnicodeWidthStr::width(title);
    let age_budget = if workspace.is_some() {
        available.saturating_sub(full_title_width.min(6) + 1)
    } else {
        available
    };
    let age = trim_to_width(age.unwrap_or(""), age_budget);
    let age_width = UnicodeWidthStr::width(age.as_str());
    let content_width = available.saturating_sub(age_width + usize::from(age_width > 0));
    let title_reserve = if reserve_full_title {
        full_title_width
    } else {
        full_title_width.min(16.max(content_width / 2))
    };
    let workspace_budget = content_width
        .saturating_sub(title_reserve + 1)
        .min(content_width / 2);
    let workspace = workspace
        .filter(|_| workspace_budget >= 8)
        .map_or_else(String::new, |path| clip_workspace(path, workspace_budget));
    let workspace_width = UnicodeWidthStr::width(workspace.as_str());
    let title_width =
        content_width.saturating_sub(workspace_width + usize::from(workspace_width > 0));
    let title = trim_to_width(title, title_width);
    let before_age = usize::from(workspace_width > 0 && age_width > 0);
    let gap = available.saturating_sub(
        UnicodeWidthStr::width(title.as_str()) + workspace_width + before_age + age_width,
    );
    let title_style = input_page_item_style(theme, focused, false);
    Line::from(vec![
        Span::styled(marker, title_style),
        Span::styled(title, title_style),
        Span::raw(" ".repeat(gap)),
        Span::styled(workspace, Style::default().fg(theme.activity.detail.fg)),
        Span::raw(" ".repeat(before_age)),
        Span::styled(age, Style::default().fg(theme.dim)),
    ])
}

fn clip_workspace(path: &str, budget: usize) -> String {
    if UnicodeWidthStr::width(path) <= budget {
        return path.to_owned();
    }
    let mut remaining = budget - UnicodeWidthStr::width("…");
    let mut start = path.len();
    for (offset, grapheme) in path.grapheme_indices(true).rev() {
        let width = UnicodeWidthStr::width(grapheme);
        let Some(next) = remaining.checked_sub(width) else {
            break;
        };
        remaining = next;
        start = offset;
    }
    format!("…{}", path[start..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_render_drives_batch_size_hides_paths_and_distinguishes_search_progress() {
        use crate::{agent::SessionSummary, resume::ResumeBatch};
        use ratatui::{backend::TestBackend, Terminal};

        for language in [crate::Language::English, crate::Language::SimplifiedChinese] {
            let config = crate::Config {
                language,
                ..Default::default()
            };
            let theme = config.theme();
            let mut page = ResumePage::loading();
            let mut viewport = crate::input_page::ViewportState::default();
            let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
            let render =
                |terminal: &mut Terminal<TestBackend>,
                 page: &mut ResumePage,
                 viewport: &mut crate::input_page::ViewportState| {
                    let rendered = terminal
                        .draw(|frame| {
                            render_resume_page(frame, frame.area(), page, viewport, &theme, &config)
                        })
                        .unwrap();
                    (0..12)
                        .map(|y| {
                            let mut text = String::new();
                            let mut x = 0;
                            while x < 60 {
                                let symbol = rendered.buffer[(x, y)].symbol();
                                text.push_str(symbol);
                                x += UnicodeWidthStr::width(symbol).max(1) as u16;
                            }
                            text
                        })
                        .collect::<Vec<_>>()
                };
            render(&mut terminal, &mut page, &mut viewport);
            let request = page.take_request("/project").unwrap();
            assert_eq!(request.limit, 3);
            page.apply_batch(
                ResumeBatch {
                    next_offset: request.limit,
                    request,
                    sessions: ["Visible title", "Second title", "Third title"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, title)| SessionSummary {
                            id: format!("/private/session-{i}.jsonl"),
                            title: title.into(),
                            live: false,
                            created_at: 0,
                            modified_at: Some(now_modified()),
                        })
                        .collect(),
                    has_more: true,
                    diagnostic: None,
                },
                "/project",
            );
            let rows = render(&mut terminal, &mut page, &mut viewport);
            assert!(rows[3].starts_with("› Visible title"));
            assert!(rows[3].ends_with("3d2h"));
            assert!(rows[4].contains("Second title"));
            assert!(rows[5].contains("Third title"));
            assert!(page.age_refresh.is_some());
            let request = page.take_request("/project").unwrap();
            assert_eq!((request.offset, request.limit), (3, 3));
            page.apply_batch(
                ResumeBatch {
                    next_offset: request.offset + 1,
                    request,
                    sessions: vec![SessionSummary {
                        id: "/private/older.jsonl".into(),
                        title: "Older title".into(),
                        live: false,
                        created_at: 0,
                        modified_at: None,
                    }],
                    has_more: true,
                    diagnostic: None,
                },
                "/project",
            );
            let rows = render(&mut terminal, &mut page, &mut viewport);
            assert!(rows[3].starts_with("› Visible title"));
            assert!(rows[6].trim_end().ends_with("Older title"));
            assert!(!rows.join("\n").contains("/private/"));
            page.query = "missing".into();
            let rows = render(&mut terminal, &mut page, &mut viewport);
            assert!(page.age_refresh.is_none());
            assert!(
                rows[3].contains(&crate::i18n::tr(language, "input_page.resume.loading")),
                "{:?}",
                rows[3]
            );
            let request = page.take_request("/project").unwrap();
            page.apply_batch(
                ResumeBatch {
                    next_offset: request.offset,
                    request,
                    sessions: Vec::new(),
                    has_more: false,
                    diagnostic: None,
                },
                "/project",
            );
            let rows = render(&mut terminal, &mut page, &mut viewport);
            assert!(
                rows[3].contains(&crate::i18n::tr(language, "input_page.resume.no_matches")),
                "{:?}",
                rows[3]
            );
        }
    }

    #[test]
    fn application_resume_reserves_right_edge_for_explicit_frontend_presence() {
        use crate::{agent::SessionSummary, input_page::ApplicationResumeRow};
        use ratatui::{backend::TestBackend, Terminal};

        let config = crate::Config {
            language: crate::Language::English,
            ..Default::default()
        };
        let theme = config.theme();
        let InputPage::Resume(mut page) = InputPageSession::application_resume().page else {
            unreachable!()
        };
        page.apply_application_list(Ok([
            (
                "current",
                "Current conversation",
                true,
                Some(now_modified()),
            ),
            (
                "control",
                "很长的中文会话标题用于检查窄列",
                false,
                Some(now_modified()),
            ),
            ("observe", "另一个没有时间的会话", false, None),
            ("empty", "Inactive conversation", false, None),
        ]
        .into_iter()
        .map(|(id, title, live, modified_at)| ApplicationResumeRow {
            session: SessionSummary {
                id: id.into(),
                title: title.into(),
                live,
                created_at: 0,
                modified_at,
            },
            workspace: "/projects/项目目录".into(),
        })
        .collect()));
        page.sel = 1;
        assert!(page.update_application_presence([
            ("observe", Some(FrontendPresence::ObserversOnly)),
            ("empty", Some(FrontendPresence::Unattached)),
            ("control", Some(FrontendPresence::Controller)),
        ]));

        for width in [50, 11, 2, 1] {
            let mut terminal = Terminal::new(TestBackend::new(width, 9)).unwrap();
            let mut viewport = crate::input_page::ViewportState::default();
            let rendered = terminal
                .draw(|frame| {
                    render_resume_page(
                        frame,
                        frame.area(),
                        &mut page,
                        &mut viewport,
                        &theme,
                        &config,
                    )
                })
                .unwrap();
            let right = width - 1;
            let buffer = rendered.buffer;
            assert_eq!(buffer[(right, 3)].symbol(), " ", "width {width}");
            for (y, expected_color) in [
                (4, theme.working_status.success.fg),
                (5, theme.working_status.running.fg),
                (6, theme.activity.label.fg),
            ] {
                let cell = &buffer[(right, y)];
                assert_eq!(cell.symbol(), "▪", "width {width}, row {y}");
                assert_eq!(cell.fg, expected_color, "width {width}, row {y}");
            }
            if width >= 2 {
                assert_eq!(buffer[(0, 4)].symbol(), "›");
                assert!(buffer[(0, 4)].modifier.contains(Modifier::BOLD));
            }
            if width == 50 {
                let current_prefix: String = (2..11).map(|x| buffer[(x, 3)].symbol()).collect();
                assert_eq!(current_prefix, "[current]");
                for y in [3, 4] {
                    let age: String = (right - 4..right)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect();
                    assert_eq!(age, "3d2h");
                }
            }
        }

        assert!(page.update_application_presence([("control", None)]));
        let mut terminal = Terminal::new(TestBackend::new(11, 9)).unwrap();
        let rendered = terminal
            .draw(|frame| {
                render_resume_page(
                    frame,
                    frame.area(),
                    &mut page,
                    &mut crate::input_page::ViewportState::default(),
                    &theme,
                    &config,
                )
            })
            .unwrap();
        assert_eq!(rendered.buffer[(10, 4)].symbol(), " ");
        assert_eq!(rendered.buffer[(10, 5)].symbol(), "▪");
    }

    fn now_modified() -> SystemTime {
        SystemTime::now() - std::time::Duration::from_secs(266_401)
    }

    #[test]
    fn resume_rows_reserve_age_space_and_never_wrap() {
        let theme = crate::Config::default().theme();
        for width in 0..80 {
            let line = render_resume_row(
                "Long 中文 session title to truncate",
                None,
                false,
                Some("3d2h"),
                true,
                width,
                &theme,
            );
            assert!(line.width() <= width);
            if width >= 6 {
                assert_eq!(line.width(), width);
                assert_eq!(line.spans.last().unwrap().content, "3d2h");
            }
        }
        let line = render_resume_row("A session", None, false, None, false, 40, &theme);
        assert!(line.spans.last().unwrap().content.is_empty());
        assert_eq!(line.spans[1].content, "A session");
    }
}
