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
        self.term.selection = Some(Selection::new(ty, point, side));
    }

    /// Moves the end of the selection, if there is one.
    pub fn select_to(&mut self, x: f32, row: i32) {
        let (point, side) = place(&self.term, x, row);
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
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
            let (from, to) = columns(&range, Line(line), last);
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
            // Cells that nothing was written to look like spaces.
            text.truncate(start + text[start..].trim_end_matches(' ').len());
            if line < range.end.line.0 {
                text.push('\n');
            }
        }
        Some(text).filter(|text| !text.is_empty())
    }

    /// The selected cells of the picture.
    pub(crate) fn selected(&self) -> Vec<Selected> {
        let Some(range) = self.range() else {
            return Vec::new();
        };
        let offset = self.term.grid().display_offset() as i32;
        let last = self.term.last_column();
        let rows = 0..self.term.screen_lines() as i32;
        let lines = rows.map(|row| (row, Line(row - offset)));
        lines
            .filter(|(_, line)| (range.start.line..=range.end.line).contains(line))
            .filter_map(|(row, line)| {
                let (from, to) = columns(&range, line, last);
                Some(Selected {
                    row: row as u16,
                    col: from.0 as u16,
                    cells: (to.0 + 1).checked_sub(from.0)? as u16,
                })
            })
            .filter(|selected| selected.cells > 0)
            .collect()
    }

    fn range(&self) -> Option<SelectionRange> {
        self.term.selection.as_ref()?.to_range(&self.term)
    }
}

/// The first and the last selected column of a line.
fn columns(range: &SelectionRange, line: Line, last: Column) -> (Column, Column) {
    let from = if range.is_block || line == range.start.line {
        range.start.column
    } else {
        Column(0)
    };
    let to = if range.is_block || line == range.end.line {
        range.end.column
    } else {
        last
    };
    (from.min(last), to.min(last))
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
