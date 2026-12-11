//! Event-driven Markdown inline styling shared by block renderers.

use std::sync::Arc;

use pulldown_cmark::{Event, LinkType, Options, Tag, TagEnd};

use crate::wrap::{LayoutLine, LinkCells};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::config::Theme;

/// Whether a source soft break starts a new logical row or is just a word
/// separator. Blocks that wrap for themselves (list items) must not turn a
/// source line break into a display row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SoftBreak {
    NewLine,
    Space,
}

/// Event-driven inline styling shared by paragraphs, headings, quotes, table
/// cells, and list items. Inline styling follows glamour dark: strong/emph turn
/// pink, inline code is a padded chip, and explicit inline links underline
/// their labels. A style stack keeps nesting correct.
///
/// Callers feed the events of the block they are already parsing. Never
/// re-parse a block's flattened text: the parser has consumed the markers by
/// then, so chips, emphasis, link URLs, and escapes silently disappear and a
/// leading `3.`/`#` in the text is eaten as a block marker.
pub(super) struct InlineBuilder<'a> {
    theme: &'a Theme,
    options: &'a super::MarkdownContext<'a>,
    base: Style,
    soft_break: SoftBreak,
    lines: Vec<LayoutLine>,
    active_link: Option<ActiveLink>,
    code_rows: Vec<usize>,
    style: Style,
    stack: Vec<Style>,
    /// Pending link/image: (url, span index on the current line at start).
    pending: Option<(String, usize)>,
    image_depth: usize,
    hidden_image_row: bool,
    hidden_image_in_link: bool,
    hid_image: bool,
}

struct ActiveLink {
    destination: Arc<str>,
    last_fragment: Option<(usize, usize)>,
}

impl<'a> InlineBuilder<'a> {
    pub(super) fn new(
        theme: &'a Theme,
        base: Style,
        soft_break: SoftBreak,
        options: &'a super::MarkdownContext<'a>,
    ) -> Self {
        Self {
            theme,
            options,
            base,
            soft_break,
            lines: vec![Line::default().into()],
            active_link: None,
            code_rows: Vec::new(),
            style: base,
            stack: Vec::new(),
            pending: None,
            image_depth: 0,
            hidden_image_row: false,
            hidden_image_in_link: false,
            hid_image: false,
        }
    }

    pub(super) fn push_event(&mut self, event: &Event, source: &str) {
        if !self.options.show_images {
            match event {
                Event::Start(Tag::Image { .. }) => {
                    self.image_depth += 1;
                    self.hid_image = true;
                    self.hidden_image_row = true;
                    self.hidden_image_in_link |= self.pending.is_some();
                    return;
                }
                Event::End(TagEnd::Image) if self.image_depth > 0 => {
                    self.image_depth -= 1;
                    return;
                }
                _ if self.image_depth > 0 => return,
                _ => {}
            }
        }
        match event {
            Event::Text(text) => self.push_text(text),
            Event::InlineMath(formula) => {
                if let Some(block) = super::math::render(formula, false) {
                    self.push_text(block.to_string().trim_end());
                } else {
                    self.push_text(source);
                }
            }
            Event::DisplayMath(_) => self.push_text(source),
            Event::Code(code) => {
                // Inline code owns an independent semantic foreground/background.
                // Padding is configurable per side via the theme's inline_code
                // semantic style; it renders as backgrounded spaces so the chip
                // reads as a padded block.
                let inline = self.theme.markdown.inline_code;
                let code_style = inline.style();
                let left = inline.padding.left();
                let right = inline.padding.right();
                if left > 0 {
                    self.lines
                        .last_mut()
                        .unwrap()
                        .line
                        .push_span(Span::styled(" ".repeat(left), code_style));
                }
                self.push_label_segment(code, code_style);
                if right > 0 {
                    self.lines
                        .last_mut()
                        .unwrap()
                        .line
                        .push_span(Span::styled(" ".repeat(right), code_style));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => self.push_text(html),
            Event::SoftBreak => match self.soft_break {
                SoftBreak::NewLine => self.break_line(),
                SoftBreak::Space => self.push_text(" "),
            },
            Event::HardBreak => self.break_line(),
            Event::Start(tag) => self.start_tag(tag),
            Event::End(tag) => self.end_tag(tag),
            _ => {}
        }
    }

    fn start_tag(&mut self, tag: &Tag) {
        match tag {
            Tag::Emphasis => {
                self.stack.push(self.style);
                self.style = self.style.patch(self.theme.markdown.emphasis.style());
            }
            Tag::Strong => {
                self.stack.push(self.style);
                self.style = self.style.patch(self.theme.markdown.strong.style());
            }
            Tag::Strikethrough => {
                self.stack.push(self.style);
                self.style = self
                    .style
                    .patch(self.theme.markdown.strikethrough.style())
                    .add_modifier(Modifier::CROSSED_OUT);
            }
            Tag::Link {
                dest_url,
                link_type,
                ..
            } => {
                self.stack.push(self.style);
                self.style = self.style.patch(self.theme.markdown.link_text.style());
                if self.options.transcript_links && *link_type == LinkType::Inline {
                    self.active_link = Some(ActiveLink {
                        destination: Arc::from(dest_url.as_ref()),
                        last_fragment: None,
                    });
                } else {
                    self.pending = Some((dest_url.to_string(), self.span_count()));
                }
            }
            Tag::Image { dest_url, .. } => {
                self.stack.push(self.style);
                self.pending = Some((dest_url.to_string(), self.span_count()));
                self.style = self.style.patch(self.theme.markdown.image.style());
            }
            _ => {}
        }
    }

    fn end_tag(&mut self, tag: &TagEnd) {
        match tag {
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.style = self.stack.pop().unwrap_or(self.base);
            }
            TagEnd::Link | TagEnd::Image => {
                if *tag == TagEnd::Link {
                    if let Some(link) = self.active_link.take() {
                        if let Some((row, index)) = link.last_fragment {
                            self.lines[row].copy.links[index].ends_here = true;
                        }
                        self.style = self.stack.pop().unwrap_or(self.base);
                        return;
                    }
                }
                let hidden_image = std::mem::take(&mut self.hidden_image_in_link);
                if let Some((url, start_idx)) = self.pending.take() {
                    if !url.is_empty() {
                        let spans = &self.lines.last().unwrap().line.spans;
                        let text: String = spans[start_idx.min(spans.len())..]
                            .iter()
                            .map(|s| s.content.as_ref())
                            .collect();
                        if text != url && !(hidden_image && text.trim().is_empty()) {
                            let url_style = self.theme.markdown.link_url.style();
                            let line = &mut self.lines.last_mut().unwrap().line;
                            line.push_span(Span::styled(" ", self.base));
                            line.push_span(Span::styled(url, url_style));
                        }
                    }
                }
                self.style = self.stack.pop().unwrap_or(self.base);
            }
            _ => {}
        }
    }

    fn push_text(&mut self, text: &str) {
        // Embedded newlines arrive with code or HTML blocks nested inside a
        // list item: they are row breaks, never literal glyphs in a span.
        let mut segments = text.split('\n');
        if let Some(first) = segments.next() {
            self.push_segment(first);
        }
        for segment in segments {
            self.break_line();
            self.push_segment(segment);
        }
    }

    fn push_segment(&mut self, text: &str) {
        // A stray carriage return would move the terminal cursor, so drop it
        // with the row break that produced it.
        self.push_label_segment(text.trim_end_matches('\r'), self.style);
    }

    fn push_label_segment(&mut self, text: &str, mut style: Style) {
        if text.is_empty() {
            return;
        }
        let row_index = self.lines.len() - 1;
        let row = &mut self.lines[row_index];
        if let Some(link) = &mut self.active_link {
            style = style.add_modifier(Modifier::UNDERLINED);
            let start = row.line.width();
            let end = start + unicode_width::UnicodeWidthStr::width(text);
            if let Some((existing_row, index)) =
                link.last_fragment.filter(|(existing_row, index)| {
                    *existing_row == row_index && row.copy.links[*index].columns.end == start
                })
            {
                debug_assert_eq!(existing_row, row_index);
                row.copy.links[index].columns.end = end;
            } else if start < end {
                link.last_fragment = Some((row_index, row.copy.links.len()));
                row.copy.links.push(LinkCells {
                    columns: start..end,
                    destination: link.destination.clone(),
                    ends_here: false,
                });
            }
        }
        row.line.push_span(Span::styled(text.to_string(), style));
    }

    pub(super) fn push_code_lines(&mut self, lines: Vec<Line<'static>>) {
        if lines.is_empty() {
            return;
        }
        if self
            .lines
            .last()
            .is_some_and(|row| row.line.spans.is_empty())
        {
            self.lines.pop();
        }
        let start = self.lines.len();
        self.code_rows.extend(start..start + lines.len());
        self.lines.extend(lines.into_iter().map(LayoutLine::from));
        self.break_line();
    }

    /// Start a new logical row (hard break, or a loose list item's next
    /// paragraph).
    pub(super) fn break_line(&mut self) {
        if std::mem::take(&mut self.hidden_image_row)
            && self.lines.last().is_some_and(|row| {
                row.line
                    .spans
                    .iter()
                    .all(|span| span.style.bg.is_none() && span.content.trim().is_empty())
            })
        {
            *self.lines.last_mut().unwrap() = Line::default().into();
        } else {
            self.lines.push(Line::default().into());
        }
    }

    fn span_count(&self) -> usize {
        self.lines.last().map_or(0, |row| row.line.spans.len())
    }

    /// True while nothing but empty rows has been collected.
    pub(super) fn is_empty(&self) -> bool {
        self.code_rows.is_empty() && self.lines.iter().all(|row| row.line.width() == 0)
    }

    pub(super) fn take_lines(&mut self) -> Vec<LayoutLine> {
        let mut lines = std::mem::replace(&mut self.lines, vec![Line::default().into()]);
        let code_rows = std::mem::take(&mut self.code_rows);
        let mut code = code_rows.iter().copied().peekable();
        for (index, row) in lines.iter_mut().enumerate() {
            if code.next_if_eq(&index).is_none() {
                trim_line_end(&mut row.line);
            }
            row.copy.clip(row.line.width());
            crate::link_copy::annotate_labelled(
                &mut row.line,
                &mut row.copy.links,
                &self.options.link_tags,
                Style::default().fg(self.theme.activity.label.fg),
            );
            row.copy.content = 0..row.line.width();
        }
        // Drop trailing empty line artifacts, not literal code rows.
        let keep = code_rows.last().map_or(0, |row| row + 1);
        while lines.len() > keep && lines.last().is_some_and(|row| row.line.width() == 0) {
            lines.pop();
        }
        lines
    }

    pub(super) fn finish(mut self) -> Vec<LayoutLine> {
        let lines = self.take_lines();
        if lines.is_empty() && !self.hid_image {
            vec![Line::default().into()]
        } else {
            lines
        }
    }
}

/// Collect inline content of a paragraph/heading/quote/table cell from its own
/// source. Soft and hard breaks split rows, matching the raw source's own line
/// breaks.
pub(super) fn collect_inlines(
    theme: &Theme,
    raw: &str,
    base: Style,
    options: &super::MarkdownContext<'_>,
) -> Vec<LayoutLine> {
    let mut builder = InlineBuilder::new(theme, base, SoftBreak::NewLine, options);
    let parser = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let source = super::math_source::MathSource::new(raw, parser);
    for (event, range) in source.events() {
        builder.push_event(&event, &raw[range]);
    }
    builder.finish()
}

/// Drop trailing plain whitespace so a stray source space cannot wrap into an
/// extra row. Whitespace carrying its own background (inline-code chip
/// padding) is content and must survive.
fn trim_line_end(line: &mut Line<'static>) {
    while let Some(last) = line.spans.last() {
        if last.style.bg.is_some() {
            break;
        }
        let trimmed = last.content.trim_end();
        if trimmed.is_empty() {
            line.spans.pop();
            continue;
        }
        if trimmed.len() != last.content.len() {
            let style = last.style;
            let text = trimmed.to_string();
            line.spans.pop();
            line.spans.push(Span::styled(text, style));
        }
        break;
    }
}
