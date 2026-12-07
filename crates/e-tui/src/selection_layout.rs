use ratatui::buffer::Buffer;

use crate::{
    mouse_selection::{SelectionCellRange, SelectionJoin},
    wrap::LayoutLine,
};

#[derive(Debug, Default)]
pub(crate) struct SelectionLayout {
    previous: Option<PresentedRow>,
    joins: Vec<(PresentedRow, PresentedRow, String)>,
    pub(crate) excluded: Vec<SelectionCellRange>,
    hits: Vec<(SelectionCellRange, String, crate::file_links::Target)>,
}

#[derive(Debug, Clone)]
struct PresentedRow {
    x: u16,
    y: u16,
    text: String,
    content: SelectionCellRange,
}

impl SelectionLayout {
    pub fn push(&mut self, x: u16, y: u16, row: &LayoutLine) {
        let width = row.line.width();
        let start = row.copy.content.start.min(width) as u16;
        let end = row.copy.content.end.min(width) as u16;
        let next = PresentedRow {
            x,
            y,
            text: row
                .line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect(),
            content: SelectionCellRange {
                x: x.saturating_add(start),
                y,
                width: end.saturating_sub(start),
            },
        };
        if let (Some(previous), Some(separator)) = (&self.previous, &row.copy.join_before) {
            if previous.x == x && previous.y.checked_add(1) == Some(y) {
                self.joins
                    .push((previous.clone(), next.clone(), separator.clone()));
            }
        }
        self.previous = Some(next);
    }

    pub fn push_transcript(&mut self, x: u16, y: u16, width: u16, row: &LayoutLine) {
        use unicode_segmentation::UnicodeSegmentation;
        use unicode_width::UnicodeWidthStr;

        self.push(x, y, row);
        if row.copy.links.is_empty() {
            return;
        }
        let mut column = 0usize;
        let mut links = row.copy.links.iter().peekable();
        for glyph in row
            .line
            .spans
            .iter()
            .flat_map(|span| span.content.graphemes(true))
        {
            let cells = glyph.width();
            let end = column + cells;
            if end > usize::from(width) {
                break;
            }
            while links
                .peek()
                .is_some_and(|range| range.columns.end <= column)
            {
                links.next();
            }
            if let Some(link) = links.peek().filter(|link| {
                link.columns.contains(&column) && end <= link.columns.end && cells > 0
            }) {
                self.hits.push((
                    SelectionCellRange {
                        x: x + column as u16,
                        y,
                        width: cells as u16,
                    },
                    glyph.to_owned(),
                    crate::file_links::Target::Link(link.destination.clone()),
                ));
            }
            column = end;
        }
    }

    pub fn close_control(&mut self, x: u16, y: u16, label: &str) {
        for (offset, glyph) in label.chars().enumerate() {
            self.hits.push((
                SelectionCellRange {
                    x: x + offset as u16,
                    y,
                    width: 1,
                },
                glyph.to_string(),
                crate::file_links::Target::ClosePanes,
            ));
        }
    }

    pub fn collect_hits(
        &self,
        buffer: &Buffer,
        owns: impl Fn(u16, u16) -> bool,
    ) -> Vec<(SelectionCellRange, crate::file_links::Target)> {
        use ratatui::style::Modifier;
        self.hits
            .iter()
            .filter_map(|(range, glyph, target)| {
                let cell = buffer.cell((range.x, range.y))?;
                let expected = match target {
                    crate::file_links::Target::ClosePanes => crate::wrap::NON_COPYABLE_MODIFIER,
                    crate::file_links::Target::Link(_) => Modifier::UNDERLINED,
                };
                (cell.symbol() == glyph
                    && !cell.modifier.contains(Modifier::HIDDEN)
                    && cell.modifier.contains(expected)
                    && (range.x..range.x + range.width).all(|x| owns(x, range.y)))
                .then(|| (*range, target.clone()))
            })
            .collect()
    }

    pub fn append(&mut self, mut other: Self) {
        self.joins.append(&mut other.joins);
        self.excluded.append(&mut other.excluded);
        self.previous = None;
    }

    pub fn collect(&self, buffer: &Buffer, owns: impl Fn(u16, u16) -> bool) -> Vec<SelectionJoin> {
        self.joins
            .iter()
            .filter(|(previous, next, _)| {
                previous.matches(buffer, &owns) && next.matches(buffer, &owns)
            })
            .map(|(previous, next, separator)| SelectionJoin {
                previous: previous.content,
                next: next.content,
                separator: separator.clone(),
            })
            .collect()
    }
}

impl PresentedRow {
    fn matches(&self, buffer: &Buffer, owns: &impl Fn(u16, u16) -> bool) -> bool {
        use ratatui::buffer::CellWidth;
        use unicode_segmentation::UnicodeSegmentation;
        let mut x = self.x;
        for glyph in self.text.graphemes(true) {
            if !buffer.area.contains((x, self.y).into()) || !owns(x, self.y) {
                return false;
            }
            let cell = &buffer[(x, self.y)];
            if cell.symbol() != glyph || cell.modifier.contains(ratatui::style::Modifier::HIDDEN) {
                return false;
            }
            x = x.saturating_add(cell.cell_width().max(1));
        }
        x <= buffer.area.right()
    }
}
