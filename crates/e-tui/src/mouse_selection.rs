//! Application-owned mouse selection over the last committed screen cells.

use std::sync::Arc;

use crate::event::PointerEvent;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cell {
    symbol: String,
    owner: u16,
    width: u16,
    copyable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Point {
    row: u16,
    column: u16,
}

/// Terminal-neutral, screen-bounded text from a successfully submitted frame.
#[derive(Debug, Clone, Default)]
pub struct SelectionFrame {
    epoch: u64,
    context: u64,
    viewport: (u16, u16),
    pane_separator: Option<u16>,
    cells: Arc<[Cell]>,
    joins: Arc<[SelectionJoin]>,
    excluded: Arc<[SelectionCellRange]>,
    hits: Arc<[(SelectionCellRange, crate::file_links::Target)]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionUpdate {
    pub changed: bool,
    pub copy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SelectionJoin {
    pub previous: SelectionCellRange,
    pub next: SelectionCellRange,
    pub separator: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SelectionCellRange {
    pub x: u16,
    pub y: u16,
    pub width: u16,
}

impl SelectionFrame {
    pub fn for_viewport(width: u16, height: u16) -> Self {
        Self {
            viewport: (width, height),
            cells: (0..height)
                .flat_map(|_| {
                    (0..width).map(|column| Cell {
                        symbol: " ".into(),
                        owner: column,
                        width: 1,
                        copyable: true,
                    })
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn set_epoch(&mut self, epoch: u64) {
        self.epoch = epoch;
    }

    pub fn context(&self) -> u64 {
        self.context
    }

    pub(crate) fn set_context(&mut self, context: u64) {
        self.context = context;
    }

    pub(crate) fn set_pane_separator(&mut self, column: Option<u16>) {
        self.pane_separator =
            column.filter(|column| *column > 0 && column.saturating_add(1) < self.viewport.0);
    }

    fn pane_bounds(&self, anchor: Point) -> (u16, u16) {
        match self.pane_separator {
            Some(separator) if anchor.column < separator => (0, separator - 1),
            Some(separator) => (separator + 1, self.viewport.0 - 1),
            None => (0, self.viewport.0.saturating_sub(1)),
        }
    }

    pub fn same_geometry(&self, other: &Self) -> bool {
        self.context == other.context
            && self.viewport == other.viewport
            && self.pane_separator == other.pane_separator
            && self.cells == other.cells
            && self.joins == other.joins
            && self.excluded == other.excluded
            && self.hits == other.hits
    }

    pub(crate) fn set_hits(&mut self, hits: Vec<(SelectionCellRange, crate::file_links::Target)>) {
        self.hits = hits.into();
    }

    pub fn has_link_at(&self, column: u16, row: u16) -> bool {
        matches!(
            self.hit(column, row),
            Some(crate::file_links::Target::Link(_))
        )
    }

    pub(crate) fn hit(&self, column: u16, row: u16) -> Option<&crate::file_links::Target> {
        self.hits
            .iter()
            .find(|(range, _)| {
                row == range.y && (range.x..range.x.saturating_add(range.width)).contains(&column)
            })
            .map(|(_, target)| target)
    }

    pub(crate) fn set_joins(&mut self, joins: Vec<SelectionJoin>) {
        self.joins = joins.into();
    }

    pub(crate) fn retain_cells(&mut self, owns: impl Fn(u16, u16) -> bool) {
        let cells = Arc::make_mut(&mut self.cells);
        for row in 0..self.viewport.1 {
            for column in 0..self.viewport.0 {
                if !owns(column, row) {
                    cells[usize::from(row) * usize::from(self.viewport.0) + usize::from(column)] =
                        Cell {
                            symbol: " ".into(),
                            owner: column,
                            width: 1,
                            copyable: true,
                        };
                }
            }
        }
    }

    pub(crate) fn exclude(&mut self, ranges: &[SelectionCellRange]) {
        for range in ranges {
            for x in range.x..range.x.saturating_add(range.width) {
                self.put_glyph_with_copyability(x, range.y, "", 1, false);
            }
        }
        self.excluded = ranges.into();
    }

    pub(crate) fn is_excluded(&self, x: u16, y: u16) -> bool {
        self.excluded.iter().any(|range| {
            range.y == y && (range.x..range.x.saturating_add(range.width)).contains(&x)
        })
    }

    pub fn matches_viewport(&self, width: u16, height: u16) -> bool {
        self.viewport == (width, height)
    }

    #[cfg(test)]
    pub(crate) fn put_glyph(&mut self, column: u16, row: u16, symbol: &str, width: u16) {
        self.put_glyph_with_copyability(column, row, symbol, width, true);
    }

    pub(crate) fn put_glyph_with_copyability(
        &mut self,
        column: u16,
        row: u16,
        symbol: &str,
        width: u16,
        copyable: bool,
    ) {
        if row >= self.viewport.1 || column >= self.viewport.0 {
            return;
        }
        let width = width.max(1).min(self.viewport.0 - column);
        let start = usize::from(row) * usize::from(self.viewport.0) + usize::from(column);
        let cells = Arc::make_mut(&mut self.cells);
        cells[start] = Cell {
            symbol: symbol.into(),
            owner: column,
            width,
            copyable,
        };
        for cell in &mut cells[start + 1..start + usize::from(width)] {
            *cell = Cell {
                symbol: String::new(),
                owner: column,
                width: 0,
                copyable,
            };
        }
    }

    fn cell(&self, column: u16, row: u16) -> &Cell {
        &self.cells[usize::from(row) * usize::from(self.viewport.0) + usize::from(column)]
    }

    fn point_at(&self, column: u16, row: u16) -> Option<Point> {
        (column < self.viewport.0 && row < self.viewport.1).then_some(Point { row, column })
    }

    fn clamp_point(&self, column: u16, row: u16) -> Option<Point> {
        self.point_at(
            column.min(self.viewport.0.saturating_sub(1)),
            row.min(self.viewport.1.saturating_sub(1)),
        )
    }

    pub(crate) fn selected_cell_ranges(
        &self,
        selection: &MouseSelection,
    ) -> Vec<SelectionCellRange> {
        let Some((start, end)) = selection.bounds_for(self) else {
            return Vec::new();
        };
        let (left, right) =
            self.pane_bounds(selection.anchor.expect("bounded selection has an anchor"));
        (start.row..=end.row)
            .map(|row| {
                let first = if row == start.row { start.column } else { left };
                let last = if row == end.row { end.column } else { right };
                let x = self.cell(first, row).owner;
                let last_owner = self.cell(last, row).owner;
                let right = last_owner + self.cell(last_owner, row).width;
                SelectionCellRange {
                    x,
                    y: row,
                    width: right - x,
                }
            })
            .collect()
    }

    fn extract(&self, selection: &MouseSelection) -> Option<String> {
        let mut ranges = self.selected_cell_ranges(selection);
        ranges.retain(|range| {
            let columns = range.x..range.x + range.width;
            let crosses_exclusion = self.excluded.iter().any(|excluded| {
                excluded.y == range.y
                    && columns.start < excluded.x.saturating_add(excluded.width)
                    && excluded.x < columns.end
            });
            !crosses_exclusion
                || columns.into_iter().any(|x| {
                    let cell = self.cell(x, range.y);
                    cell.copyable && !cell.symbol.trim().is_empty()
                })
        });
        let joins = ranges
            .windows(2)
            .map(|pair| {
                let previous = pair[0];
                let next = pair[1];
                self.joins.iter().find(|join| {
                    let end = join.previous.x + join.previous.width;
                    join.previous.y == previous.y
                        && join.next.y == next.y
                        && join.previous.width > 0
                        && join.next.width > 0
                        && previous.x < end
                        && previous.x + previous.width >= end
                        && next.x <= join.next.x
                        && next.x + next.width > join.next.x
                })
            })
            .collect::<Vec<_>>();
        let mut text = String::new();
        for (index, range) in ranges.iter().enumerate() {
            let incoming = index.checked_sub(1).and_then(|index| joins[index]);
            let outgoing = joins.get(index).copied().flatten();
            if index > 0 {
                text.push_str(incoming.map_or("\n", |join| join.separator.as_str()));
            }
            let start = incoming.map_or(range.x, |join| range.x.max(join.next.x));
            let end = outgoing.map_or(range.x + range.width, |join| {
                (range.x + range.width).min(join.previous.x + join.previous.width)
            });
            let mut line = String::new();
            for column in start..end {
                let cell = self.cell(column, range.y);
                if cell.copyable {
                    line.push_str(&cell.symbol);
                }
            }
            if outgoing.is_none() {
                line.truncate(line.trim_end_matches(' ').len());
            }
            text.push_str(&line);
        }
        text.chars().any(|c| !c.is_whitespace()).then_some(text)
    }
}

/// Interaction state holds coordinates and identity, never a screen buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MouseSelection {
    epoch: Option<u64>,
    anchor: Option<Point>,
    focus: Option<Point>,
    dragging: bool,
    moved: bool,
}

impl MouseSelection {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn holds(&self, frame: &SelectionFrame) -> bool {
        self.dragging && self.epoch == Some(frame.epoch())
    }

    pub fn handle(&mut self, event: PointerEvent, frame: &SelectionFrame) -> SelectionUpdate {
        let before = self.clone();
        let mut copy = None;
        if self.epoch.is_some_and(|epoch| epoch != frame.epoch()) {
            self.clear();
        }
        match event {
            PointerEvent::Wheel { .. }
            | PointerEvent::FocusLost
            | PointerEvent::MiddlePress { .. } => self.clear(),
            PointerEvent::PrimaryPress { column, row } => {
                self.clear();
                if frame.epoch() != 0 {
                    if let Some(point) = frame.point_at(column, row).filter(|point| {
                        Some(point.column) != frame.pane_separator
                            && !frame.is_excluded(point.column, point.row)
                    }) {
                        self.epoch = Some(frame.epoch());
                        self.anchor = Some(point);
                        self.focus = Some(point);
                        self.dragging = true;
                    }
                }
            }
            PointerEvent::PrimaryDrag { column, row }
            | PointerEvent::PrimaryRelease { column, row } => {
                if self.dragging {
                    let (left, right) = frame.pane_bounds(self.anchor.expect("drag has an anchor"));
                    self.focus = frame.clamp_point(column.clamp(left, right), row);
                    self.moved |= self.anchor != Some(Point { column, row });
                    if matches!(event, PointerEvent::PrimaryRelease { .. }) {
                        self.dragging = false;
                        copy = frame.extract(self);
                    }
                }
            }
        }
        SelectionUpdate {
            changed: *self != before,
            copy,
        }
    }

    fn bounds_for(&self, frame: &SelectionFrame) -> Option<(Point, Point)> {
        if self.epoch != Some(frame.epoch()) || !self.moved {
            return None;
        }
        let (anchor, focus) = (self.anchor?, self.focus?);
        Some((anchor.min(focus), anchor.max(focus)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;

    fn frame(lines: &[&str]) -> SelectionFrame {
        let mut frame = SelectionFrame::for_viewport(20, lines.len() as u16);
        frame.set_epoch(1);
        for (row, line) in lines.iter().enumerate() {
            let mut column = 0;
            for glyph in line.graphemes(true) {
                let width = glyph.width() as u16;
                frame.put_glyph(column, row as u16, glyph, width);
                column += width;
            }
        }
        frame
    }

    fn drag(
        frame: &SelectionFrame,
        start: (u16, u16),
        end: (u16, u16),
    ) -> (MouseSelection, Option<String>) {
        let mut selection = MouseSelection::default();
        selection.handle(
            PointerEvent::PrimaryPress {
                column: start.0,
                row: start.1,
            },
            frame,
        );
        let copied = selection
            .handle(
                PointerEvent::PrimaryRelease {
                    column: end.0,
                    row: end.1,
                },
                frame,
            )
            .copy;
        (selection, copied)
    }

    #[test]
    fn screen_ranges_include_adjacent_panes_in_both_directions() {
        let frame = frame(&["left  │ right", "bottom"]);
        let forward = drag(&frame, (1, 0), (2, 1)).1;
        assert_eq!(forward.as_deref(), Some("eft  │ right\nbot"));
        assert_eq!(drag(&frame, (2, 1), (1, 0)).1, forward);
    }

    #[test]
    fn split_pane_rows_exclude_neighboring_text_and_clamp_crossing_drags() {
        let mut frame = frame(&["left  | right", "bottom| next"]);
        frame.set_pane_separator(Some(6));
        assert_eq!(drag(&frame, (1, 0), (2, 1)).1.as_deref(), Some("eft\nbot"));
        assert_eq!(drag(&frame, (2, 1), (1, 0)).1.as_deref(), Some("eft\nbot"));
        assert_eq!(
            drag(&frame, (1, 0), (18, 1)).1.as_deref(),
            Some("eft\nbottom")
        );
        assert_eq!(
            drag(&frame, (8, 0), (10, 1)).1.as_deref(),
            Some("right\n nex")
        );
        assert_eq!(
            drag(&frame, (10, 1), (8, 0)).1.as_deref(),
            Some("right\n nex")
        );
        let (selection, copied) = drag(&frame, (8, 0), (0, 1));
        assert_eq!(copied.as_deref(), Some("right\n"));
        assert!(frame
            .selected_cell_ranges(&selection)
            .iter()
            .all(|range| range.x > 6));
        assert!(drag(&frame, (6, 0), (10, 1)).1.is_none());
        let mut other = frame.clone();
        other.set_pane_separator(Some(7));
        assert!(!frame.same_geometry(&other));
    }

    #[test]
    fn wide_combining_and_zwj_graphemes_are_emitted_once() {
        let frame = frame(&["A界🙂e\u{301}👩‍💻Z"]);
        let (selection, copied) = drag(&frame, (2, 0), (7, 0));
        assert_eq!(copied.as_deref(), Some("界🙂e\u{301}👩‍💻"));
        assert_eq!(
            frame.selected_cell_ranges(&selection),
            vec![SelectionCellRange {
                x: 1,
                y: 0,
                width: 7
            }]
        );
        assert_eq!(drag(&frame, (1, 0), (2, 0)).1.as_deref(), Some("界"));
    }

    #[test]
    fn visual_spaces_and_blank_rows_have_one_policy() {
        let frame = frame(&["  a  b\u{a0}  ", "", "  end "]);
        assert_eq!(
            drag(&frame, (0, 0), (8, 2)).1.as_deref(),
            Some("  a  b\u{a0}\n\n  end")
        );
        assert_eq!(drag(&frame, (0, 0), (2, 0)).1.as_deref(), Some("  a"));
        assert!(drag(&frame, (15, 0), (19, 1)).1.is_none());
    }

    #[test]
    fn drag_clamps_to_viewport_not_to_text() {
        let frame = frame(&["first", "last"]);
        assert_eq!(
            drag(&frame, (0, 0), (200, 200)).1.as_deref(),
            Some("first\nlast")
        );
        assert!(drag(&frame, (200, 0), (0, 0)).1.is_none());
    }

    #[test]
    fn click_unmatched_reports_and_cancel_do_not_copy() {
        let frame = frame(&["text"]);
        assert!(drag(&frame, (0, 0), (0, 0)).1.is_none());
        for cancel in [
            PointerEvent::FocusLost,
            PointerEvent::Wheel {
                up: true,
                column: 0,
                row: 0,
            },
        ] {
            let mut selection = MouseSelection::default();
            selection.handle(PointerEvent::PrimaryPress { column: 0, row: 0 }, &frame);
            selection.handle(cancel, &frame);
            selection.handle(PointerEvent::PrimaryDrag { column: 3, row: 0 }, &frame);
            assert!(selection
                .handle(PointerEvent::PrimaryRelease { column: 3, row: 0 }, &frame)
                .copy
                .is_none());
            assert!(!selection.is_dragging());
        }
    }

    #[test]
    fn only_committed_compatible_epochs_can_copy() {
        let first = frame(&["text"]);
        let mut next = first.clone();
        next.set_epoch(2);
        assert!(first.same_geometry(&next));
        next.set_context(3);
        assert!(!first.same_geometry(&next));
        assert!(!first.same_geometry(&SelectionFrame::for_viewport(21, 1)));
        let mut selection = MouseSelection::default();
        selection.handle(PointerEvent::PrimaryPress { column: 0, row: 0 }, &first);
        assert!(selection
            .handle(PointerEvent::PrimaryRelease { column: 3, row: 0 }, &next)
            .copy
            .is_none());
        next.set_epoch(0);
        assert!(drag(&next, (0, 0), (3, 0)).1.is_none());
    }
}
