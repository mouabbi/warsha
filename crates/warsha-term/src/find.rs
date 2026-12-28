//! Finding text in the output, also far above the screen.
//!
//! The search of the engine can jump over its own end near wide letters, and then never stops. This
//! one goes through each row once.

use std::ops::RangeInclusive;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::Flags;

use crate::engine::Engine;
use crate::select::Selected;

/// More places than this are not counted.
pub const MOST: usize = 1000;
/// In bytes. Nobody types more.
const LONGEST: usize = 1000;
/// For the marks in the picture, a line that takes many rows is read this far above and below it.
const ROWS_BESIDE: i32 = 100;

type Match = RangeInclusive<Point>;

/// How many places have the text, and which one is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// From 1, which is the newest one. 0 when there is none.
    pub place: usize,
    /// At most [`MOST`].
    pub count: usize,
}

/// The text to find.
#[derive(Clone, Debug)]
pub(crate) struct Finder {
    letters: Vec<char>,
    /// The text has a large letter, so they count.
    is_exact: bool,
}

impl Finder {
    /// `None` when there is nothing to find.
    fn new(text: &str) -> Option<Self> {
        let is_exact = text.chars().any(char::is_uppercase);
        let letters = text.chars().map(|c| folded(c, is_exact)).collect();
        (!text.is_empty() && text.len() <= LONGEST).then_some(Self { letters, is_exact })
    }

    /// The places in one line, the last one first. They do not lie over each other: `--` is in
    /// `----` twice, not three times.
    fn places(&self, line: &[Letter]) -> Vec<Match> {
        let mut places = Vec::new();
        let mut end = line.len();
        while let Some(start) = end.checked_sub(self.letters.len()) {
            let here = &line[start..end];
            let mut both = here.iter().zip(&self.letters);
            if both.all(|(letter, wanted)| folded(letter.c, self.is_exact) == *wanted) {
                places.push(here[0].start..=here[here.len() - 1].end);
                end = start;
            } else {
                end -= 1;
            }
        }
        places
    }
}

fn folded(c: char, is_exact: bool) -> char {
    if is_exact {
        return c;
    }
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    // Two small letters can have the same large one, as in Greek.
    let large = only(c.to_uppercase()).unwrap_or(c);
    only(large.to_lowercase()).unwrap_or(large)
}

/// `None` when one letter becomes several.
fn only(mut letters: impl Iterator<Item = char>) -> Option<char> {
    letters.next().filter(|_| letters.next().is_none())
}

/// A letter of the output and its cells.
pub(crate) struct Letter {
    pub c: char,
    pub start: Point,
    pub end: Point,
}

impl Engine {
    /// Finds a text as it is written. Large letters count only when the text has one. The newest
    /// place is selected and scrolled into the picture. While the user types on, the choice stays
    /// where it is, if it still fits.
    pub fn find(&mut self, text: &str) -> Found {
        let is_new = self.finder.is_none();
        self.finder = Finder::new(text);
        let now = self.chosen().filter(|_| !is_new);
        self.choose(|places| {
            let now = now?;
            places.iter().position(|place| *place.start() <= now)
        })
    }

    /// Goes to the next older or newer place, and around at the end.
    pub fn find_next(&mut self, is_older: bool) -> Found {
        let now = self.chosen();
        self.choose(|places| {
            let now = now?;
            let last = places.len().checked_sub(1)?;
            if is_older {
                places.iter().position(|place| *place.start() < now)
            } else {
                let newer = places.iter().rposition(|place| *place.start() > now);
                Some(newer.unwrap_or(last))
            }
        })
    }

    /// The chosen place stays selected.
    pub fn end_find(&mut self) {
        self.finder = None;
    }

    fn chosen(&self) -> Option<Point> {
        self.range().map(|range| range.start)
    }

    /// `pick` gets the places from the newest to the oldest. Without an answer it is the newest.
    fn choose(&mut self, pick: impl FnOnce(&[Match]) -> Option<usize>) -> Found {
        self.unselect();
        let Some(finder) = &self.finder else {
            return Found::default();
        };
        let top = self.term.topmost_line();
        let mut bottom = self.term.bottommost_line();
        let mut places: Vec<Match> = Vec::new();
        while bottom >= top && places.len() < MOST {
            let first = self.first_row(bottom, top);
            places.extend(finder.places(&self.letters(first, bottom)));
            bottom = first - 1;
        }
        places.truncate(MOST);
        let at = pick(&places).unwrap_or(0);
        let Some(place) = places.get(at) else {
            return Found::default();
        };
        let mut selection = Selection::new(SelectionType::Simple, *place.start(), Side::Left);
        selection.update(*place.end(), Side::Right);
        self.term.selection = Some(selection);
        self.term.scroll_to_point(*place.start());
        Found {
            place: at + 1,
            count: places.len(),
        }
    }

    /// The cells of the picture that have the text.
    pub(crate) fn found(&self) -> Vec<Selected> {
        let Some(finder) = &self.finder else {
            return Vec::new();
        };
        let first = Line(-(self.term.grid().display_offset() as i32));
        let last: Line = first + self.term.screen_lines() - 1;
        let top = (first - ROWS_BESIDE).max(self.term.topmost_line());
        let below = (last + ROWS_BESIDE).min(self.term.bottommost_line());
        let mut bottom = last;
        while bottom < below && self.goes_on(bottom) {
            bottom += 1;
        }
        let mut found = Vec::new();
        while bottom >= first {
            let start = self.first_row(bottom, top);
            for place in finder.places(&self.letters(start, bottom)) {
                let range = SelectionRange::new(*place.start(), *place.end(), false);
                found.extend(self.cells(&range));
            }
            bottom = start - 1;
        }
        found.sort_unstable_by_key(|cells| (cells.row, cells.col));
        found
    }

    /// Whether the line goes on in the next row.
    pub(crate) fn goes_on(&self, row: Line) -> bool {
        let end = &self.term.grid()[row][self.term.last_column()];
        end.flags.contains(Flags::WRAPLINE)
    }

    /// The row where the line of this one begins, but not above `top`.
    pub(crate) fn first_row(&self, mut row: Line, top: Line) -> Line {
        while row > top && self.goes_on(row - 1) {
            row -= 1;
        }
        row
    }

    pub(crate) fn letters(&self, first: Line, last: Line) -> Vec<Letter> {
        let columns = self.term.columns();
        let mut letters: Vec<Letter> = Vec::new();
        // The empty cell before a wide letter that did not fit in the row belongs to it.
        let mut before = None;
        let mut is_wide = false;
        for row in first.0..=last.0 {
            for column in 0..columns {
                let point = Point::new(Line(row), Column(column));
                let cell = &self.term.grid()[point];
                if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                    before = Some(point);
                } else if is_wide
                    && cell.flags.contains(Flags::WIDE_CHAR_SPACER)
                    && let Some(letter) = letters.last_mut()
                {
                    letter.end = point;
                } else {
                    let start = before.take().unwrap_or(point);
                    let (c, end) = (cell.c, point);
                    letters.push(Letter { c, start, end });
                }
                // Without its letter, the second half is an empty cell.
                is_wide = cell.flags.contains(Flags::WIDE_CHAR);
            }
        }
        letters
    }
}
