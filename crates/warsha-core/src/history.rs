//! The terminals that the user was in, to go back and forward as in a browser.

use crate::layout::PaneId;

const MOST: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Back,
    Forward,
}

#[derive(Clone, Debug, Default)]
pub struct History {
    /// The oldest first. Some can have closed.
    list: Vec<PaneId>,
    /// The place of the one with the focus.
    at: usize,
}

impl History {
    /// The focus is in this pane now. Nothing changes when it was there before.
    pub fn visit(&mut self, pane: PaneId) {
        if self.list.get(self.at) == Some(&pane) {
            return;
        }
        self.list.truncate(self.at + 1);
        self.list.push(pane);
        if self.list.len() > MOST {
            self.list.remove(0);
        }
        self.at = self.list.len() - 1;
    }

    /// The next pane on this way that is still open and is another one than now.
    pub fn next(&self, way: Way, is_open: impl Fn(PaneId) -> bool) -> Option<PaneId> {
        self.place(way, is_open).map(|(_, pane)| pane)
    }

    /// The same, and goes there.
    pub fn step(&mut self, way: Way, is_open: impl Fn(PaneId) -> bool) -> Option<PaneId> {
        let (at, pane) = self.place(way, is_open)?;
        self.at = at;
        Some(pane)
    }

    fn place(&self, way: Way, is_open: impl Fn(PaneId) -> bool) -> Option<(usize, PaneId)> {
        let now = self.list.get(self.at)?;
        let places = self.list.iter().copied().enumerate();
        let fits = |(_, pane): &(usize, PaneId)| pane != now && is_open(*pane);
        match way {
            Way::Back => places.take(self.at).rfind(fits),
            Way::Forward => places.skip(self.at + 1).find(fits),
        }
    }
}
