//! The workspaces of a window: which terminals each one has, and which one is shown.

use std::collections::BTreeMap;

use crate::layout::{
    Divider, DividerId, DropZone, Layout, MAX_PANES, MIN_PANE, PaneId, Rect, Side,
};

use crate::workspace::{Pane, Window};

/// A layout of terminals. The sidebar shows it as one group.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    /// Part of its name. It never changes.
    pub number: u64,
    /// Given by the user.
    pub name: Option<String>,
    pub layout: Layout,
    /// The terminal that has the focus while the workspace is shown. Always in the layout, and
    /// never hidden by another one that is zoomed.
    pub active: PaneId,
    /// The sidebar hides its terminals.
    pub collapsed: bool,
}

impl Space {
    pub fn title(&self) -> String {
        let usual = || format!("Workspace {}", self.number);
        self.name.clone().unwrap_or_else(usual)
    }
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

    /// What was open in this window, or one workspace with one pane. New panes get numbers from
    /// `next` on.
    pub fn open(window: &Window, next: PaneId) -> Self {
        let numbers = window.workspaces.iter().filter_map(|w| w.number);
        let last = numbers.filter(is_number).max().unwrap_or(0);
        let mut spaces = Self {
            list: Vec::new(),
            shown: 0,
            next_pane: next.0,
            next_space: last + 1,
        };
        for (place, workspace) in window.workspaces.iter().enumerate() {
            let panes = workspace.layout.panes();
            // Another pane would be hidden by the one that is zoomed.
            let active = (workspace.layout.zoomed())
                .or(workspace.focus.filter(|pane| panes.contains(pane)))
                .or(panes.first().copied());
            let Some(active) = active else {
                continue;
            };
            let is_free = |number: &u64| !spaces.list.iter().any(|space| space.number == *number);
            let number = workspace.number.filter(is_number).filter(is_free);
            let number = number.unwrap_or_else(|| {
                spaces.next_space += 1;
                spaces.next_space - 1
            });
            if place <= window.active {
                spaces.shown = spaces.list.len();
            }
            spaces.list.push(Space {
                number,
                name: workspace.name.as_deref().and_then(clean_name),
                layout: workspace.layout.clone(),
                active,
                collapsed: workspace.collapsed,
            });
        }
        if spaces.list.is_empty() {
            spaces.add();
        }
        spaces
    }

    /// Writes what is open into `window`, with the last folder and the shell of each pane that
    /// `known` knows. What the window holds besides stays. Returns whether something changed.
    pub fn keep_in(&self, window: &mut Window, known: impl Fn(PaneId) -> Option<Pane>) -> bool {
        let before = window.workspaces.clone();
        let mut old = std::mem::take(&mut window.workspaces);
        // A pane can have moved to another workspace.
        let mut panes = BTreeMap::new();
        for workspace in &mut old {
            panes.append(&mut workspace.panes);
        }
        for space in &self.list {
            let same = old.iter().position(|w| w.number == Some(space.number));
            let mut workspace = same.map(|at| old.swap_remove(at)).unwrap_or_default();
            workspace.number = Some(space.number);
            workspace.name = space.name.clone();
            workspace.layout = space.layout.clone();
            workspace.focus = Some(space.active);
            workspace.collapsed = space.collapsed;
            workspace.panes = (space.layout.panes().into_iter())
                .map(|pane| {
                    let mut kept = panes.remove(&pane).unwrap_or_default();
                    if let Some(now) = known(pane) {
                        kept.folder = now.folder.or(kept.folder);
                        kept.shell = now.shell;
                    }
                    (pane, kept)
                })
                .collect();
            window.workspaces.push(workspace);
        }
        let is_moved = std::mem::replace(&mut window.active, self.shown) != self.shown;
        is_moved || window.workspaces != before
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

    /// Gives a workspace a name. Without one, or with its usual one, it has the usual one again.
    pub fn rename(&mut self, number: u64, name: &str) {
        if let Some(space) = self.list.iter_mut().find(|space| space.number == number) {
            space.name = None;
            space.name = clean_name(name).filter(|name| *name != space.title());
        }
    }

    /// Hides the terminals of a workspace in the sidebar, or shows them again.
    pub fn collapse(&mut self, number: u64) {
        if let Some(space) = self.list.iter_mut().find(|space| space.number == number) {
            space.collapsed = !space.collapsed;
        }
    }

    /// Adds a workspace with one pane, and shows it.
    pub fn add(&mut self) -> PaneId {
        let pane = self.new_pane();
        self.push(pane);
        pane
    }

    /// Adds a workspace with this pane, and shows it.
    fn push(&mut self, pane: PaneId) {
        self.list.push(Space {
            number: self.next_space,
            name: None,
            layout: Layout::new(pane),
            active: pane,
            collapsed: false,
        });
        self.next_space += 1;
        self.shown = self.list.len() - 1;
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

    /// Moves a pane to another one, in the same workspace or in another one, and gives it the
    /// focus. Returns whether it moved. Nothing changes when a pane would get too small.
    pub fn dock(&mut self, pane: PaneId, target: PaneId, zone: DropZone, area: Rect) -> bool {
        self.attempt(|spaces| {
            let (from, to) = (spaces.place(pane)?, spaces.place(target)?);
            if pane == target {
                return None;
            }
            match zone {
                _ if from == to => spaces.list[to].layout.dock(pane, target, zone).ok()?,
                DropZone::Centre => {
                    let source = &mut spaces.list[from];
                    source.layout.replace(pane, target).ok()?;
                    if source.active == pane {
                        source.active = target;
                    }
                    spaces.list[to].layout.replace(target, pane).ok()?;
                }
                DropZone::Edge(side) => {
                    spaces.list[to].layout.split(target, pane, side).ok()?;
                    spaces.take_out(from, pane)?;
                }
            }
            if !spaces.focus(pane) {
                return None;
            }
            let areas = spaces.shown()?.layout.areas(area);
            let is_small = |(p, room): &(PaneId, Rect)| match zone {
                DropZone::Edge(side) => {
                    (*p == pane || *p == target) && room.length(side.axis()) < MIN_PANE
                }
                DropZone::Centre => false,
            };
            (!areas.iter().any(is_small)).then_some(())
        })
    }

    /// Moves a pane to the workspace with this number, beside its active pane, and gives it the
    /// focus. Returns whether it moved.
    pub fn move_to(&mut self, pane: PaneId, number: u64, area: Rect) -> bool {
        let Some(space) = self.list.iter().find(|space| space.number == number) else {
            return false;
        };
        let target = space.active;
        !space.layout.contains(pane)
            && [Side::Right, Side::Bottom]
                .into_iter()
                .any(|side| self.dock(pane, target, DropZone::Edge(side), area))
    }

    /// Moves a pane to a new workspace, and gives it the focus. Returns whether it moved: a pane
    /// that is alone already has a workspace of its own.
    pub fn move_to_new(&mut self, pane: PaneId) -> bool {
        self.attempt(|spaces| {
            let from = spaces.place(pane)?;
            if spaces.list[from].layout.panes().len() < 2 {
                return None;
            }
            spaces.take_out(from, pane)?;
            spaces.push(pane);
            Some(())
        })
    }

    /// Keeps what `change` did only if it worked.
    fn attempt(&mut self, change: impl FnOnce(&mut Self) -> Option<()>) -> bool {
        let mut new = self.clone();
        let worked = change(&mut new).is_some();
        if worked {
            *self = new;
        }
        worked
    }

    /// Takes a pane out. A workspace without panes goes too.
    pub fn close(&mut self, pane: PaneId) -> Closed {
        let had_focus = self.active() == Some(pane);
        let at = self.place(pane);
        if at.and_then(|at| self.take_out(at, pane)).is_none() {
            return Closed::Unknown;
        }
        match self.active() {
            None => Closed::Last,
            Some(next) if had_focus => Closed::Focus(next),
            Some(_) => Closed::Beside,
        }
    }

    /// Takes a pane out of the workspace at this place in the list.
    fn take_out(&mut self, at: usize, pane: PaneId) -> Option<()> {
        let space = self.list.get_mut(at)?;
        match space.layout.close(pane).ok()? {
            Some(next) if space.active == pane => space.active = next,
            Some(_) => {}
            None => {
                self.list.remove(at);
                // The one before takes the place of the last one.
                if self.shown > at || self.shown == self.list.len() {
                    self.shown = self.shown.saturating_sub(1);
                }
            }
        }
        Some(())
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

/// Room for some words. The sidebar shows less.
const LONGEST_NAME: usize = 80;

fn clean_name(name: &str) -> Option<String> {
    // Without signs that nobody sees, some of which turn the direction of the text around them.
    let is_right = |c: &char| {
        !c.is_control()
            && !matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let name: String = name
        .trim()
        .chars()
        .filter(is_right)
        .take(LONGEST_NAME)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Whether a file can say this number of a workspace. There is always room for more above it.
fn is_number(number: &u64) -> bool {
    (1..1 << 53).contains(number)
}

/// The width of the sidebar, limited to 28% of the window, but never too narrow to read
/// (SPEC.md, section 5.1).
pub fn sidebar_width(wanted: f32, window: f32) -> f32 {
    const SMALLEST: f32 = 170.0;
    wanted.clamp(SMALLEST, (window * 0.28).max(SMALLEST))
}
