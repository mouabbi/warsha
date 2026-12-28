//! Selecting text with the mouse, and the text to copy.

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::Flags;

use crate::engine::Engine;

/// Where a word ends. A colon is part of it, so that a double click takes all of `C:\work`, of a
/// web address, and of `main.rs:12`.
pub(crate) const BETWEEN_WORDS: &str = ",│`|\"' ()[]{}<>\t";

/// How much one step of the mouse selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Letter,
    Word,
    /// Whole lines, as the program wrote them.
    Line,
    /// The same columns of each row.
    Block,
}

/// Selected cells beside each other, on a row of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    pub row: u16,
    pub col: u16,
    pub cells: u16,
}

impl Engine {
    /// Begins a selection at a place in the picture, counted in cells. It can lie outside.
    pub fn select(&mut self, by: By, x: f32, row: i32) {
        let ty = match by {
            By::Letter => SelectionType::Simple,
            By::Word => SelectionType::Semantic,
            By::Line => SelectionType::Lines,
            By::Block => SelectionType::Block,
        };
        let (point, side) = place(&self.term, x, row);
        // For a bracket, the engine would look for the other one, through the whole history and at
        // each picture. It is a word of its own here.
        self.bracket = None;
        if by == By::Word && "()[]{}<>".contains(self.term.grid()[point].c) {
            self.bracket = Some(point);
            let mut selection = Selection::new(SelectionType::Simple, point, Side::Left);
            selection.update(point, Side::Right);
            self.term.selection = Some(selection);
            return;
        }
        self.term.selection = Some(Selection::new(ty, point, side));
    }

    /// Moves the end of the selection. Returns whether there is one, if only from a click.
    pub fn select_to(&mut self, x: f32, row: i32) -> bool {
        let (point, mut side) = place(&self.term, x, row);
        // The mouse moves a little while it clicks. The bracket stays selected.
        if self.bracket == Some(point) {
            side = Side::Right;
        }
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
        self.term.selection.is_some()
    }

    pub fn unselect(&mut self) {
        self.term.selection = None;
    }

    /// Whether cells are selected. A click alone selects none.
    pub fn has_selection(&self) -> bool {
        self.range().is_some()
    }

    /// The selected text. A line that the program wrote as one comes back as one, however many
    /// rows it takes. `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        let range = self.range()?;
        let grid = self.term.grid();
        let last = grid.last_column();
        let mut text = String::new();
        for line in range.start.line.0..=range.end.line.0 {
            let row = &grid[Line(line)];
            let (from, to) = self.columns(&range, Line(line));
            let start = text.len();
            for cell in (from.0..=to.0).map(|col| &row[Column(col)]) {
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                // The cells after a tab hold spaces.
                text.push(if cell.c == '\t' { ' ' } else { cell.c });
                text.extend(cell.zerowidth().into_iter().flatten());
            }
            let goes_on = !range.is_block && row[last].flags.contains(Flags::WRAPLINE);
            if goes_on && to == last {
                continue;
            }
            // Cells that nothing was written to look like spaces. Spaces before more text stay.
            let mut after = (to.0 + 1..=last.0).map(|col| &row[Column(col)]);
            if range.is_block || after.all(|cell| cell.c == ' ') {
                text.truncate(start + text[start..].trim_end_matches(' ').len());
            }
            if line < range.end.line.0 {
                text.push('\n');
            }
        }
        Some(text).filter(|text| !text.is_empty())
    }

    /// The selected cells of the picture.
    pub(crate) fn selected(&self) -> Vec<Selected> {
        let range = self.range();
        range.map_or_else(Vec::new, |range| self.cells(&range))
    }

    /// The part of a range that is in the picture.
    pub(crate) fn cells(&self, range: &SelectionRange) -> Vec<Selected> {
        let offset = self.term.grid().display_offset() as i32;
        let rows = 0..self.term.screen_lines() as i32;
        let lines = rows.map(|row| (row, Line(row - offset)));
        lines
            .filter(|(_, line)| (range.start.line..=range.end.line).contains(line))
            .filter_map(|(row, line)| {
                let (from, to) = self.columns(range, line);
                Some(Selected {
                    row: row as u16,
                    col: from.0 as u16,
                    cells: (to.0 + 1).checked_sub(from.0)? as u16,
                })
            })
            .filter(|selected| selected.cells > 0)
            .collect()
    }

    pub(crate) fn range(&self) -> Option<SelectionRange> {
        self.term.selection.as_ref()?.to_range(&self.term)
    }

    /// The first and the last selected column of a line. Half of a wide letter takes all of it.
    fn columns(&self, range: &SelectionRange, line: Line) -> (Column, Column) {
        let last = self.term.last_column();
        let from = if range.is_block || line == range.start.line {
            range.start.column.min(last)
        } else {
            Column(0)
        };
        let to = if range.is_block || line == range.end.line {
            range.end.column.min(last)
        } else {
            last
        };
        let row = &self.term.grid()[line];
        let is_second = row[from].flags.contains(Flags::WIDE_CHAR_SPACER);
        let is_first = row[to].flags.contains(Flags::WIDE_CHAR);
        (
            Column(from.0 - usize::from(is_second && from.0 > 0)),
            Column(to.0 + usize::from(is_first && to < last)),
        )
    }
}

/// The cell at a place in the picture, and which half of it. Above and below the picture, it is
/// the start and the end.
fn place<T: EventListener>(term: &Term<T>, x: f32, row: i32) -> (Point, Side) {
    let last_row = term.screen_lines() as i32 - 1;
    let last = term.last_column();
    let x = match row {
        _ if row < 0 => 0.0,
        _ if row > last_row => f32::MAX,
        _ => x,
    };
    let row = row.clamp(0, last_row);
    let line = Line(row - term.grid().display_offset() as i32);
    // Also when `x` is no number.
    let col = Column(x.max(0.0) as usize);
    if col > last {
        return (Point::new(line, last), Side::Right);
    }
    let side = if x.fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    (Point::new(line, col), side)
}
