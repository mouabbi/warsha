//! The workspaces of a window: which terminals each one has, and which one is shown.

use crate::layout::{Divider, DividerId, Layout, MAX_PANES, MIN_PANE, PaneId, Rect, Side};

/// A layout of terminals. The sidebar shows it as one group.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    /// Part of its name. It never changes.
    pub number: u64,
    pub layout: Layout,
    /// The terminal that has the focus while the workspace is shown. Always in the layout, and
    /// never hidden by another one that is zoomed.
    pub active: PaneId,
}

/// What to do after a pane closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// This pane is not here, or not any more.
    Unknown,
    /// The focus stays where it is.
    Beside,
    /// The focus was in this pane, and goes to another one, maybe in another workspace.
    Focus(PaneId),
    /// It was the last one.
    Last,
}

/// Numbers of panes and workspaces are never used twice, so an answer that comes late means the
/// right one or nothing.
#[derive(Clone, Debug)]
pub struct Spaces {
    /// Empty only after [`Closed::Last`].
    list: Vec<Space>,
    /// The place in `list` of the one shown.
    shown: usize,
    next_pane: u64,
    next_space: u64,
}

impl Default for Spaces {
    fn default() -> Self {
        Self::new()
    }
}

impl Spaces {
    /// One workspace with one pane.
    pub fn new() -> Self {
        let mut spaces = Self {
            list: Vec::new(),
            shown: 0,
            next_pane: 1,
            next_space: 1,
        };
        spaces.add();
        spaces
    }

    pub fn list(&self) -> &[Space] {
        &self.list
    }

    /// The workspace shown, or `None` when the last pane closed.
    pub fn shown(&self) -> Option<&Space> {
        self.list.get(self.shown)
    }

    /// The pane that has the focus.
    pub fn active(&self) -> Option<PaneId> {
        self.shown().map(|space| space.active)
    }

    /// Adds a workspace with one pane, and shows it.
    pub fn add(&mut self) -> PaneId {
        let active = self.new_pane();
        self.list.push(Space {
            number: self.next_space,
            layout: Layout::new(active),
            active,
        });
        self.next_space += 1;
        self.shown = self.list.len() - 1;
        active
    }

    /// Puts a new pane beside one of the workspace shown, and gives it the focus. Returns `None`
    /// when there is no room: `area` is the size of the whole layout in logical pixels.
    pub fn split(&mut self, pane: PaneId, side: Side, area: Rect) -> Option<PaneId> {
        let space = self.list.get_mut(self.shown)?;
        let areas = space.layout.areas(area);
        let (_, room) = areas.iter().find(|(p, _)| *p == pane)?;
        // Two parts that nobody can read are of no use.
        if room.length(side.axis()) < 2.0 * MIN_PANE || areas.len() >= MAX_PANES {
            return None;
        }
        let new = PaneId(self.next_pane);
        space.layout.split(pane, new, side).ok()?;
        space.active = new;
        self.next_pane += 1;
        Some(new)
    }

    /// Takes a pane out. A workspace without panes goes too.
    pub fn close(&mut self, pane: PaneId) -> Closed {
        let Some(at) = self.place(pane) else {
            return Closed::Unknown;
        };
        let had_focus = self.active() == Some(pane);
        let space = &mut self.list[at];
        match space.layout.close(pane) {
            Ok(Some(next)) if space.active == pane => space.active = next,
            Ok(Some(_)) => {}
            Ok(None) => {
                self.list.remove(at);
                // The one before takes the place of the last one.
                if self.shown > at || self.shown == self.list.len() {
                    self.shown = self.shown.saturating_sub(1);
                }
            }
            Err(_) => return Closed::Unknown,
        }
        match self.active() {
            None => Closed::Last,
            Some(next) if had_focus => Closed::Focus(next),
            Some(_) => Closed::Beside,
        }
    }

    /// Gives a pane the focus and shows its workspace. Returns whether the pane is here.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        let Some(at) = self.place(pane) else {
            return false;
        };
        self.shown = at;
        let space = &mut self.list[at];
        space.active = pane;
        if let Some(zoomed) = space.layout.zoomed()
            && zoomed != pane
        {
            // The pane would stay hidden.
            let _ = space.layout.toggle_zoom(zoomed);
        }
        true
    }

    /// Shows one pane of the workspace over the whole area, or all again.
    pub fn zoom(&mut self, pane: PaneId) {
        if let Some(space) = self.list.get_mut(self.shown)
            && space.layout.toggle_zoom(pane).is_ok()
        {
            space.active = pane;
        }
    }

    /// The pane on this side of the one with the focus.
    pub fn neighbour(&self, side: Side) -> Option<PaneId> {
        let space = self.shown()?;
        space.layout.neighbour(space.active, side)
    }

    /// The divider with this name, if it can still be seen.
    pub fn divider(&self, id: DividerId, area: Rect) -> Option<Divider> {
        let dividers = self.shown()?.layout.dividers(area);
        dividers.into_iter().find(|divider| divider.id == id)
    }

    /// See [`Layout::drag_divider`].
    pub fn drag_divider(&mut self, id: DividerId, position: f64, area: Rect) {
        if let Some(space) = self.list.get_mut(self.shown) {
            // A divider that is gone cannot be dragged.
            let _ = space.layout.drag_divider(id, position, area);
        }
    }

    fn place(&self, pane: PaneId) -> Option<usize> {
        let mut spaces = self.list.iter();
        spaces.position(|space| space.layout.contains(pane))
    }

    fn new_pane(&mut self) -> PaneId {
        let pane = PaneId(self.next_pane);
        self.next_pane += 1;
        pane
    }
}

/// The width of the sidebar, limited to 28% of the window, but never too narrow to read
/// (SPEC.md, section 5.1).
pub fn sidebar_width(wanted: f32, window: f32) -> f32 {
    const SMALLEST: f32 = 170.0;
    wanted.clamp(SMALLEST, (window * 0.28).max(SMALLEST))
}
