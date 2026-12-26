use std::collections::VecDeque;

use super::{Layout, PaneId};

const MAX_STEPS: usize = 50;

/// A layout with the pane that had the focus.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub layout: Layout,
    pub focus: Option<PaneId>,
}

/// Undo and redo for the layout of one workspace.
///
/// Undo can bring a closed pane back and take a new pane away. The caller compares the panes
/// before and after, and asks the user before it ends a program. If the user refuses, it calls
/// the opposite, [`History::redo`] or [`History::undo`]. Once a program has really ended, call
/// [`History::forget`], so that undo cannot bring back a pane with nothing in it.
///
/// A pane that is not shown can still run while [`History::contains`] it. Check this after
/// [`History::record`], [`History::forget`] and [`History::clear`], which drop states: such a pane can no longer come
/// back by undo or redo, so offer it to the user in another way.
#[derive(Debug, Default)]
pub struct History {
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
}

impl History {
    /// Remembers the state before a change. For a drag, call it once at the start.
    pub fn record(&mut self, before: Snapshot) {
        self.future.clear();
        if self.past.len() == MAX_STEPS {
            self.past.pop_front();
        }
        self.past.push_back(before);
    }

    /// Returns the state before the last change. `now` is kept for redo.
    pub fn undo(&mut self, now: Snapshot) -> Option<Snapshot> {
        let before = self.past.pop_back()?;
        self.future.push(now);
        Some(before)
    }

    pub fn redo(&mut self, now: Snapshot) -> Option<Snapshot> {
        let after = self.future.pop()?;
        self.past.push_back(now);
        Some(after)
    }

    /// Whether undo or redo can show this pane again.
    pub fn contains(&self, pane: PaneId) -> bool {
        self.past
            .iter()
            .chain(&self.future)
            .any(|s| s.layout.contains(pane))
    }

    /// Removes every state that shows this pane.
    pub fn forget(&mut self, pane: PaneId) {
        self.past.retain(|s| !s.layout.contains(pane));
        self.future.retain(|s| !s.layout.contains(pane));
    }

    /// Call this when a pane moves to or from another workspace: an old state could show it twice.
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }
}
