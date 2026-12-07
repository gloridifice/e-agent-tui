//! Markdown table layout and atomic rendering.

use ratatui::{
    style::Style,
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::{
    config::Theme,
    render::RenderLine,
    wrap::{CopyRow, LayoutLine},
};

use super::{collect_inlines, MarkdownContext, MAX_CELL_WIDTH};

// ---------------------------------------------------------------------------
// Table
// ---------------------------------------------------------------------------

pub(super) fn render_table(
    raw: &str,
    unit: u64,
    theme: &Theme,
    options: &MarkdownContext<'_>,
    out: &mut Vec<RenderLine>,
) {
    // Parse cells line-by-line from the raw markdown (keeps the source map
    // exact and avoids another pulldown pass).
    let rows: Vec<Vec<String>> = raw
        .lines()
        .filter(|l| !l.trim().starts_with("|:")) // alignment row?
        .filter_map(|line| {
            let t = line.trim();
            if !t.starts_with('|') {
                return None;
            }
            let mut cells: Vec<String> = t.split('|').map(|c| c.trim().to_string()).collect();
            if !cells.is_empty() && cells[0].is_empty() {
                cells.remove(0);
            }
            if !cells.is_empty() && cells.last().map_or(false, |c| c.is_empty()) {
                cells.pop();
            }
            if cells.is_empty() {
                return None;
            }
            Some(cells)
        })
        .collect();
    if rows.is_empty() {
        // Fall back: plain lines (should not happen for a real table block).
        for (i, line) in raw.lines().enumerate() {
            out.push(RenderLine {
                line: Line::from(Span::styled(line.to_string(), theme.markdown.text.style())),
                unit,
                raw_line: Some(i),
                atomic: false,
                fill: false,
                code_body: false,
                copy: None,
                math_image: None,
            });
        }
        return;
    }

    let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
    let has_header = rows.len() >= 2
        && rows[1]
            .iter()
            .all(|c| c.chars().all(|ch| ch == '-' || ch == ':'));

    let mut widths: Vec<usize> = vec![1; cols];
    let mut min_widths: Vec<usize> = vec![1; cols];
    let mut layouts: Vec<Vec<TableCellLayout>> = Vec::with_capacity(rows.len());
    for (r, row) in rows.iter().enumerate() {
        let base = if has_header && r == 0 {
            theme.markdown.table_header.style()
        } else {
            theme.markdown.text.style()
        };
        let mut row_layouts = Vec::with_capacity(cols);
        for c in 0..cols {
            let cell = row.get(c).map(String::as_str).unwrap_or("");
            let layout = TableCellLayout::new(theme, cell, base, options);
            widths[c] = widths[c].max(layout.width);
            min_widths[c] = min_widths[c].max(layout.min_width);
            row_layouts.push(layout);
        }
        layouts.push(row_layouts);
    }
    if options.content_width.is_none() {
        for width in &mut widths {
            *width = (*width).min(MAX_CELL_WIDTH);
        }
    }
    let widths = match options.content_width {
        Some(limit) => fit_table_widths(&widths, &min_widths, limit),
        None => widths,
    };

    let dim_style = theme.markdown.table_border.style();
    let body_rows: Vec<usize> = (0..rows.len())
        .filter(|r| !(*r == 1 && has_header))
        .collect();
    let push_row = |out: &mut Vec<RenderLine>, row_idx: usize| {
        if row_idx != 0 {
            push_plain(out, unit, table_border("├", "┼", "┤", &widths), dim_style);
        }
        push_table_cell_rows(
            out,
            unit,
            dim_style,
            &widths,
            &layouts[row_idx],
            options.content_width.is_some(),
        );
    };

    push_plain(out, unit, table_border("┌", "┬", "┐", &widths), dim_style);
    for &r in &body_rows {
        push_row(out, r);
    }
    push_plain(out, unit, table_border("└", "┴", "┘", &widths), dim_style);
}

/// One single-span styled row (table borders).
fn push_plain(out: &mut Vec<RenderLine>, unit: u64, s: String, style: Style) {
    out.push(RenderLine {
        line: Line::from(Span::styled(s, style)),
        unit,
        raw_line: None,
        atomic: true,
        fill: false,
        code_body: false,
        copy: None,
        math_image: None,
    });
}

fn table_border(left: &str, mid: &str, right: &str, widths: &[usize]) -> String {
    let mut s = String::from(left);
    for (i, w) in widths.iter().enumerate() {
        if i > 0 {
            s.push_str(mid);
        }
        s.push_str(&"─".repeat(w + 2));
    }
    s.push_str(right);
    s
}

/// Cached inline rendering for one table cell, used both for column sizing
/// and for wrapping the cell body to the chosen column width.
struct TableCellLayout {
    lines: Vec<LayoutLine>,
    width: usize,
    min_width: usize,
}

impl TableCellLayout {
    fn new(theme: &Theme, text: &str, base: Style, options: &MarkdownContext<'_>) -> Self {
        let lines = collect_inlines(theme, text, base, options);
        let rendered_width = lines.iter().map(|row| row.line.width()).max().unwrap_or(0);
        let width = rendered_width.max(1);
        let min_width = max_grapheme_width(text).max(1).min(width);
        Self {
            lines,
            width,
            min_width,
        }
    }
}

fn max_grapheme_width(text: &str) -> usize {
    text.grapheme_indices(true)
        .map(|(_, grapheme)| UnicodeWidthStr::width(grapheme))
        .max()
        .unwrap_or(0)
}

/// Shrink natural column widths until the whole boxed table fits `max_width`.
/// Columns never go below their widest grapheme so CJK/emoji do not split.
fn fit_table_widths(natural: &[usize], min: &[usize], max_width: usize) -> Vec<usize> {
    let cols = natural.len();
    if cols == 0 {
        return Vec::new();
    }
    let border = 3 * cols + 1;
    if max_width <= border {
        return min.to_vec();
    }
    let budget = max_width - border;
    let total_natural: usize = natural.iter().sum();
    if total_natural <= budget {
        return natural.to_vec();
    }
    let total_min: usize = min.iter().sum();
    if total_min >= budget {
        return min.to_vec();
    }
    let flexible_natural: usize = natural.iter().zip(min.iter()).map(|(n, m)| n - m).sum();
    let flexible_budget = budget - total_min;
    let mut widths: Vec<usize> = natural
        .iter()
        .zip(min.iter())
        .map(|(n, m)| {
            if flexible_natural == 0 {
                *m
            } else {
                m + (n - m) * flexible_budget / flexible_natural
            }
        })
        .collect();
    let mut overflow = widths.iter().sum::<usize>().saturating_sub(budget);
    let mut indices: Vec<usize> = (0..cols).collect();
    indices.sort_by_key(|&i| std::cmp::Reverse(widths[i] - min[i]));
    for i in indices {
        while overflow > 0 && widths[i] > min[i] {
            widths[i] -= 1;
            overflow -= 1;
        }
    }
    widths
}

/// Emit one table row as multiple visual lines when cells wrap. The row's
/// inline layouts are already styled; missing continuation rows are padded
/// with spaces so all vertical borders stay aligned.
fn push_table_cell_rows(
    out: &mut Vec<RenderLine>,
    unit: u64,
    dim_style: Style,
    widths: &[usize],
    row_layouts: &[TableCellLayout],
    wrap: bool,
) {
    let mut cell_lines = Vec::with_capacity(row_layouts.len());
    let mut height = 1usize;
    for (i, layout) in row_layouts.iter().enumerate() {
        let width = widths.get(i).copied().unwrap_or(1);
        let mut lines = Vec::new();
        if wrap {
            lines.extend(layout.lines.iter().flat_map(|row| row.clone().wrap(width)));
        } else if let Some(row) = layout.lines.first() {
            lines.push(row.clone().clip(width));
        }
        height = height.max(lines.len());
        cell_lines.push(lines);
    }

    for row in 0..height {
        let mut spans = vec![Span::styled("│", dim_style)];
        let mut column = 1;
        let mut links = Vec::new();
        for (i, w) in widths.iter().enumerate() {
            spans.push(Span::styled(" ", dim_style));
            let mut used = 0;
            if let Some(cell) = cell_lines.get(i).and_then(|lines| lines.get(row)) {
                spans.extend(cell.line.spans.iter().cloned());
                used = cell.line.width();
                links.extend(cell.copy.links.iter().cloned().map(|mut link| {
                    link.columns.start += column + 1;
                    link.columns.end += column + 1;
                    link
                }));
            }
            spans.push(Span::styled(
                " ".repeat(w.saturating_sub(used)),
                Style::default(),
            ));
            spans.push(Span::styled(" │", dim_style));
            column += (*w).max(used) + 3;
        }
        out.push(RenderLine {
            line: Line::from(spans),
            unit,
            raw_line: None,
            atomic: true,
            fill: false,
            code_body: false,
            copy: Some(CopyRow {
                content: 0..column,
                links,
                ..Default::default()
            }),
            math_image: None,
        });
    }
}
