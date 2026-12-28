//! Finding text in the output, also far above the screen.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

use crate::engine::Engine;
use crate::select::Selected;

/// More places than this are not counted.
pub const MOST: usize = 1000;
/// A match can begin this many rows above the picture, in a line that takes many rows.
const ROWS_ABOVE: i32 = 100;

/// How many places have the text, and which one is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// From 1, which is the newest one. 0 when there is none.
    pub place: usize,
    /// At most [`MOST`].
    pub count: usize,
}

impl Engine {
    /// Finds a text as it is written. Large letters count only when the text has one. The newest
    /// place is selected and scrolled into the picture. While the user types on, the choice stays
    /// where it is, if it still fits.
    pub fn find(&mut self, text: &str) -> Found {
        let is_new = self.finder.is_none();
        // It fails only when the text is much too long.
        self.finder = Some(text)
            .filter(|text| !text.is_empty())
            .and_then(|text| RegexSearch::new(&escaped(text)).ok());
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
        let Some(mut finder) = self.finder.take() else {
            return Found::default();
        };
        let bottom = Point::new(self.term.bottommost_line(), self.term.last_column());
        let top = Point::new(self.term.topmost_line(), Column(0));
        let places = RegexIter::new(bottom, top, Direction::Left, &self.term, &mut finder);
        let places: Vec<Match> = places.take(MOST).collect();
        self.finder = Some(finder);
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
    pub(crate) fn found(&mut self) -> Vec<Selected> {
        let Some(mut finder) = self.finder.take() else {
            return Vec::new();
        };
        let first = -(self.term.grid().display_offset() as i32);
        let last = first + self.term.screen_lines() as i32 - 1;
        let above = Line((first - ROWS_ABOVE).max(self.term.topmost_line().0));
        let above = self
            .term
            .line_search_left(Point::new(Line(first), Column(0)))
            .max(Point::new(above, Column(0)));
        let end = Point::new(Line(last), self.term.last_column());
        let places = RegexIter::new(above, end, Direction::Right, &self.term, &mut finder);
        let found = places
            .flat_map(|place| {
                let range = SelectionRange::new(*place.start(), *place.end(), false);
                self.cells(&range)
            })
            .collect();
        self.finder = Some(finder);
        found
    }
}

/// So that no sign has a special meaning.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}
