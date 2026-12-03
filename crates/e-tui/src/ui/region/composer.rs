use ratatui::{
    layout::{Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::{i18n::Language, input::InputState, theme::Theme};
use unicode_width::UnicodeWidthStr;

pub(crate) enum BottomHint<'a> {
    Tip(&'a crate::tips::TipLine),
    SideOpening(Language, &'static str),
}

fn status_label<'a>(
    input: &InputState,
    shell_name: &'a str,
    macros: &crate::prompt_macros::PromptMacros,
) -> &'a str {
    if input.matched_macro(macros).is_some() {
        "macro"
    } else if input.is_shell_command() {
        shell_name
    } else {
        ""
    }
}

fn rule_budget(
    width: u16,
    input: &InputState,
    shell_name: &str,
    macros: &crate::prompt_macros::PromptMacros,
) -> usize {
    let label = status_label(input, shell_name, macros);
    let reserved = if label.is_empty() {
        0
    } else {
        (label.width() + 2).min(usize::from(width.saturating_sub(4))) + 1
    };
    usize::from(width.saturating_sub(6)).saturating_sub(reserved)
}

pub(crate) fn tips_width(
    width: u16,
    input: &InputState,
    shell_name: &str,
    macros: &crate::prompt_macros::PromptMacros,
    entries: &[&crate::agent::DelegatedTask],
) -> usize {
    let budget = rule_budget(width, input, shell_name, macros);
    let strip = super::task_strip::fit(entries, budget);
    budget.saturating_sub(strip.width)
}

pub(crate) fn render_link_copy_hint(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    language: Language,
) {
    frame.render_widget(
        Paragraph::new(crate::i18n::tr(language, "input.link_copy_hint"))
            .style(Style::default().fg(theme.ok)),
        area,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    frame: &mut Frame,
    area: Rect,
    input: &InputState,
    theme: &Theme,
    horizontal_padding: u16,
    model_hint: Option<&str>,
    catalogs: &crate::CatalogModel,
    shell_name: &str,
    macros: &crate::prompt_macros::PromptMacros,
    entries: &[&crate::agent::DelegatedTask],
    retry_frame: &'static str,
    hint: Option<BottomHint<'_>>,
    focused: bool,
    selection: &mut crate::selection_layout::SelectionLayout,
) -> Option<Position> {
    let cursor = super::super::input::render_focused_input(
        frame,
        area,
        input,
        theme,
        horizontal_padding,
        model_hint,
        catalogs,
        macros,
        focused,
    );
    super::super::input::record_selection(selection, area, input, horizontal_padding, model_hint);
    let label = status_label(input, shell_name, macros);
    if !label.is_empty() && area.width > 4 && area.height > 1 {
        frame.buffer_mut().set_line(
            area.x + 2,
            area.bottom() - 1,
            &Line::styled(format!(" {label} "), theme.input.status_hint.style()),
            area.width - 4,
        );
    }
    if area.height > 1 {
        let budget = rule_budget(area.width, input, shell_name, macros);
        let mut strip = super::task_strip::fit(entries, budget);
        let tip_budget = budget.saturating_sub(strip.width);
        let line = match hint {
            Some(BottomHint::SideOpening(language, spinner)) if budget >= spinner.width() + 2 => {
                let label = crate::wrap::ellipsize_text(
                    &crate::i18n::tr(language, "input.side_opening"),
                    budget - spinner.width() - 1,
                );
                let text = format!(" {label} {spinner} ");
                strip = super::task_strip::fit(entries, budget.saturating_sub(text.width()));
                Some(Line::styled(
                    text,
                    Style::default().fg(theme.working_status.running.fg),
                ))
            }
            Some(BottomHint::Tip(tip))
                if tip.budget == tip_budget && tip_budget >= crate::tips::MIN_TIP_COLUMNS =>
            {
                let style = Style::default().fg(theme.activity.detail.fg);
                let mut spans = vec![Span::raw(" ")];
                spans.extend(tip.segments.iter().map(|(text, keyword)| {
                    Span::styled(
                        text.as_str(),
                        if *keyword {
                            style.add_modifier(Modifier::BOLD | Modifier::ITALIC)
                        } else {
                            style
                        },
                    )
                }));
                spans.push(Span::raw(" "));
                Some(Line::from(spans))
            }
            _ => None,
        };
        if strip.width > 0 {
            let x = area.x + 2 + (usize::from(area.width.saturating_sub(6)) - budget) as u16;
            frame.buffer_mut().set_line(
                x,
                area.bottom() - 1,
                &strip.line(theme, retry_frame),
                strip.width as u16,
            );
        }
        if let Some(line) = line {
            let width = line.width() as u16;
            frame
                .buffer_mut()
                .set_line(area.right() - 2 - width, area.bottom() - 1, &line, width);
        }
    }
    cursor
}
