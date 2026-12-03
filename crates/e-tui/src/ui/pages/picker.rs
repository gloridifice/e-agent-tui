use super::*;
use crate::{
    input_page::picker::{Column, ModelPicker, BACKENDS},
    model_picker::{ModelDiscovery, ModelRouteTarget},
};
use ratatui::{style::Color, widgets::Wrap};
use unicode_width::UnicodeWidthStr;

pub(super) fn preferred_body_rows(page: &ModelPicker) -> usize {
    let options = if page.effort.is_some() {
        page.efforts().len() + 1
    } else {
        page.models().len()
    };
    BACKENDS.len().max(page.providers.len()).max(options) + 2
}

pub(super) fn render_picker(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    page: &ModelPicker,
    config: &crate::Config,
    theme: &Theme,
) {
    let regions = input_page_shell(frame, area, theme);
    let tr = |key| crate::i18n::tr(config.language, key);
    let title = if page.effort.is_some() {
        format!(
            "{}: {}",
            tr("input_page.picker.effort"),
            page.model.as_deref().unwrap_or_default()
        )
    } else if page.show_providers() {
        tr("input_page.picker.three_columns")
    } else {
        tr("input_page.picker.two_columns")
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("❯ ", Style::default().fg(theme.input.hint.fg)),
            Span::styled("/model  ", Style::default().fg(theme.fg)),
            Span::styled(safe_label(&title), Style::default().fg(theme.dim)),
        ])),
        regions.header,
    );

    let info_height = regions.body.height.saturating_sub(1).min(2);
    let rows =
        Layout::vertical([Constraint::Min(0), Constraint::Length(info_height)]).split(regions.body);
    let visible = usize::from(rows[0].height);
    let agent_width = if page.show_providers() {
        rows[0].width / 4
    } else {
        rows[0].width / 3
    }
    .clamp(1, 17);
    let provider_width = (rows[0].width / 3).clamp(1, 28);
    let columns = if page.show_providers() {
        Layout::horizontal([
            Constraint::Length(agent_width),
            Constraint::Length(1),
            Constraint::Length(provider_width),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(rows[0])
    } else {
        Layout::horizontal([
            Constraint::Length(agent_width),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(rows[0])
    };
    let agent_index = BACKENDS
        .iter()
        .position(|id| *id == page.backend)
        .unwrap_or(0);
    let agent_rows = BACKENDS
        .into_iter()
        .skip(start(agent_index, visible))
        .take(visible)
        .map(|backend| {
            let selected = backend == page.current_backend;
            let browsed = backend == page.backend;
            let style = browse_style(theme, browsed, page.column == Column::Agent, selected);
            let dot = match page.status(backend) {
                ModelDiscovery::Checking => Color::Gray,
                ModelDiscovery::Unavailable { .. } => theme.err,
                ModelDiscovery::Available { .. } => theme.ok,
            };
            let width = usize::from(columns[0].width);
            let prefix = if width >= 5 {
                if selected {
                    "✓ "
                } else {
                    "  "
                }
            } else {
                ""
            };
            let suffix = if width >= 3 { " ●" } else { "●" };
            Line::from(vec![
                Span::styled(prefix, style),
                Span::styled(
                    label(
                        backend.name(),
                        width.saturating_sub(prefix.width() + suffix.width()),
                    ),
                    style,
                ),
                Span::styled(suffix, Style::default().fg(dot)),
            ])
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(agent_rows), columns[0]);

    if page.show_providers() {
        let selected_index = page
            .providers
            .iter()
            .position(|p| Some(&p.id) == page.provider.as_ref())
            .unwrap_or(0);
        let providers = page
            .providers
            .iter()
            .skip(start(selected_index, visible))
            .take(visible)
            .map(|p| {
                let browsed = Some(&p.id) == page.provider.as_ref();
                let style = browse_style(theme, browsed, page.column == Column::Provider, false);
                Line::styled(
                    format!(
                        "{} {}",
                        if browsed { "›" } else { " " },
                        label(&p.name, usize::from(columns[2].width.saturating_sub(2)))
                    ),
                    style,
                )
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(providers), columns[2]);
    }
    for separator in (1..columns.len()).step_by(2) {
        for y in rows[0].y..rows[0].bottom() {
            if let Some(cell) = frame
                .buffer_mut()
                .cell_mut(Position::new(columns[separator].x, y))
            {
                cell.set_symbol("│").set_fg(theme.diff.separator.fg);
            }
        }
    }
    let model_area = columns[columns.len() - 1];
    let items = if let Some(selected) = &page.effort {
        let mut items = vec![(None, tr("input_page.picker.unset_effort"))];
        items.extend(
            page.efforts()
                .iter()
                .map(|e| (Some(e.id.clone()), e.name.clone())),
        );
        let index = items.iter().position(|(id, _)| id == selected).unwrap_or(0);
        items
            .into_iter()
            .skip(start(index, visible))
            .take(visible)
            .map(|(id, name)| {
                let focused = &id == selected;
                Line::styled(
                    format!(
                        "{} {}",
                        if focused { "›" } else { " " },
                        label(&name, usize::from(model_area.width.saturating_sub(2)))
                    ),
                    input_page_item_style(theme, focused, false),
                )
            })
            .collect::<Vec<_>>()
    } else if page.backend_default() {
        let selected = page.backend == page.current_backend
            && page.current_target == Some(ModelRouteTarget::BackendDefault);
        vec![Line::styled(
            format!(
                "{} {}",
                if selected { "●" } else { "○" },
                label(
                    &tr("input_page.picker.backend_default"),
                    usize::from(model_area.width.saturating_sub(2))
                )
            ),
            input_page_item_style(theme, page.column == Column::Model, selected),
        )]
    } else {
        let index = page
            .models()
            .iter()
            .position(|m| Some(&m.id) == page.model.as_ref())
            .unwrap_or(0);
        let provider = page.provider.as_deref().unwrap_or_default();
        page.models().iter().skip(start(index, visible)).take(visible).map(|model| {
            let selected = page.backend == page.current_backend && matches!(&page.current_target, Some(ModelRouteTarget::Exact(route)) if route.provider == provider && route.model == model.id);
            let focused = page.column == Column::Model && Some(&model.id) == page.model.as_ref();
            let style = input_page_item_style(theme, focused, selected);
            let mark = config.route_letter(page.backend, provider, &model.id)
                .filter(|&letter| config.key_mapping.model_letter_available(letter))
                .map(|letter| format!(" [{letter}]"))
                .unwrap_or_default();
            let text_width = usize::from(model_area.width).saturating_sub(2 + mark.width());
            let effort = config.route_effort(page.backend, provider, model)
                .map(|effort| label(&format!(" {effort}"), text_width.saturating_sub(1))).unwrap_or_default();
            let name_width = text_width.saturating_sub(effort.width());
            Line::from(vec![
                Span::styled(if selected { "● " } else { "○ " }, style),
                Span::styled(label(&model.name, name_width), style),
                Span::styled(effort, Style::default().fg(theme.activity.label.fg)),
                Span::styled(mark, Style::default().fg(theme.dim)),
            ])
        }).collect()
    };
    frame.render_widget(Paragraph::new(items), model_area);

    let (status, detail) = match page.status(page.backend) {
        ModelDiscovery::Checking => ("input_page.picker.checking", None),
        ModelDiscovery::Available { note, .. } => (
            if page.backend_default() {
                "input_page.picker.no_catalog"
            } else {
                "input_page.picker.available"
            },
            note.as_deref(),
        ),
        ModelDiscovery::Unavailable { reason } => {
            ("input_page.picker.unavailable", Some(reason.as_str()))
        }
    };
    let current = if page.current_backend == page.backend {
        format!(
            " {}",
            tr(if page.detached {
                "input_page.picker.pending"
            } else {
                "input_page.picker.active"
            })
        )
    } else {
        String::new()
    };
    let mut explanation = format!("{}{current} · {}", page.backend.name(), tr(status));
    if let Some(note) = detail.filter(|note| !note.is_empty()) {
        explanation.push_str(": ");
        explanation.push_str(&safe_label(note));
    }
    if let (Column::Model, Some(provider), Some(model)) = (page.column, &page.provider, &page.model)
    {
        let available = usize::from(rows[1].width);
        explanation = label(&explanation, available);
        explanation.push('\n');
        explanation.push_str(&safe_label(&format!("{provider}/{model}")));
    }
    frame.render_widget(
        Paragraph::new(explanation)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(theme.dim)),
        rows[1],
    );
    let hint = page_key_hints(config, KeyScope::Page);
    let hint = if page.effort.is_none() {
        format!("{hint}   {}", tr("input_page.model.marks_hint"))
    } else {
        hint
    };
    frame.render_widget(
        Paragraph::new(hint).style(Style::default().fg(theme.dim)),
        regions.footer,
    );
}

fn safe_label(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn label(value: &str, width: usize) -> String {
    if width == 0 {
        String::new()
    } else {
        trim_to_width(&safe_label(value), width)
    }
}

fn start(index: usize, visible: usize) -> usize {
    index.saturating_sub(visible.saturating_sub(1))
}

fn browse_style(theme: &Theme, browsed: bool, focused_column: bool, selected: bool) -> Style {
    if browsed && !focused_column && !selected {
        Style::default().fg(theme.ok)
    } else {
        input_page_item_style(theme, browsed && focused_column, selected)
    }
}
