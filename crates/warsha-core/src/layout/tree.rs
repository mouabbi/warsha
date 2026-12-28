use super::{Axis, MAX_PANES, MIN_PANE, PaneId, Rect, Side};

const RATIOS: std::ops::RangeInclusive<f64> = 0.1..=0.9;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    Pane(PaneId),
    Split(Box<Split>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Split {
    pub(super) axis: Axis,
    /// The share of the first part, between 0 and 1.
    pub(super) ratio: f64,
    pub(super) first: Node,
    pub(super) second: Node,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// The pane is not in this layout.
    UnknownPane(PaneId),
    /// The pane is already in this layout.
    DuplicatePane(PaneId),
    /// The divider is gone, because its panes closed or moved, or hidden by a zoomed pane.
    UnknownDivider,
    /// The layout has [`MAX_PANES`] already.
    TooManyPanes,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownPane(pane) => write!(f, "pane {} is not in this layout", pane.0),
            Self::DuplicatePane(pane) => write!(f, "pane {} is already in this layout", pane.0),
            Self::UnknownDivider => write!(f, "this divider is not visible any more"),
            Self::TooManyPanes => write!(f, "a layout cannot have more than {MAX_PANES} panes"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// Names a divider by what it separates, so that it never means another one after a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DividerId {
    axis: Axis,
    /// The last pane of the first part and the first pane of the second part. No other split has
    /// the same two.
    between: (PaneId, PaneId),
}

impl DividerId {
    /// The two panes that name it.
    pub fn panes(self) -> [PaneId; 2] {
        [self.between.0, self.between.1]
    }
}

/// The line between the two parts of a split.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    pub id: DividerId,
    pub axis: Axis,
    /// The area of the whole split.
    pub area: Rect,
    /// The place of the line: `x` for a horizontal split, `y` for a vertical one.
    pub position: f64,
}

/// A tree of splits with a pane at the end of each branch.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    try_from = "super::saved::SavedLayout",
    into = "super::saved::SavedLayout"
)]
pub struct Layout {
    pub(super) root: Option<Node>,
    pub(super) zoomed: Option<PaneId>,
}

impl Layout {
    pub fn new(pane: PaneId) -> Self {
        Self {
            root: Some(Node::Pane(pane)),
            zoomed: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// All panes, from left to right and top to bottom in tree order.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        if let Some(root) = &self.root {
            root.collect(&mut panes);
        }
        panes
    }

    pub fn contains(&self, pane: PaneId) -> bool {
        self.root.as_ref().is_some_and(|root| root.contains(pane))
    }

    /// The pane that hides all others, if any.
    pub fn zoomed(&self) -> Option<PaneId> {
        self.zoomed
    }

    /// Cuts `at` in two halves and puts `new` on the given side.
    pub fn split(&mut self, at: PaneId, new: PaneId, side: Side) -> Result<(), LayoutError> {
        if self.panes().len() >= MAX_PANES {
            return Err(LayoutError::TooManyPanes);
        }
        if self.contains(new) {
            return Err(LayoutError::DuplicatePane(new));
        }
        let place = self.root.as_mut().and_then(|root| root.find_mut(at));
        let place = place.ok_or(LayoutError::UnknownPane(at))?;
        let (first, second) = if side.is_first() {
            (new, at)
        } else {
            (at, new)
        };
        *place = Node::Split(Box::new(Split {
            axis: side.axis(),
            ratio: 0.5,
            first: Node::Pane(first),
            second: Node::Pane(second),
        }));
        self.zoomed = None;
        Ok(())
    }

    /// Takes a pane out, and its neighbour in the tree gets the room. Returns the pane to focus
    /// next, or `None` when the layout is now empty.
    pub fn close(&mut self, pane: PaneId) -> Result<Option<PaneId>, LayoutError> {
        let panes = self.panes();
        let at = panes
            .iter()
            .position(|p| *p == pane)
            .ok_or(LayoutError::UnknownPane(pane))?;
        self.root = self.root.take().and_then(|root| root.without(pane));
        let single = matches!(self.root, Some(Node::Pane(_)));
        if self.zoomed == Some(pane) || single {
            self.zoomed = None;
        }
        Ok(if at == 0 {
            panes.get(1).copied()
        } else {
            Some(panes[at - 1])
        })
    }

    /// Gives every pane of a row or column the same room.
    pub fn equalize(&mut self) {
        if let Some(root) = &mut self.root {
            root.equalize();
        }
    }

    /// Shows one pane over the whole area, or all panes again. Does nothing for a single pane.
    pub fn toggle_zoom(&mut self, pane: PaneId) -> Result<(), LayoutError> {
        if !self.contains(pane) {
            return Err(LayoutError::UnknownPane(pane));
        }
        let single = matches!(self.root, Some(Node::Pane(_)));
        self.zoomed = (self.zoomed != Some(pane) && !single).then_some(pane);
        Ok(())
    }

    /// Moves the nearest divider around `pane` that can go in this direction. `area` is the area
    /// of the whole layout, in the same unit as `by`. Returns whether there was such a divider.
    pub fn resize(
        &mut self,
        pane: PaneId,
        towards: Side,
        by: f64,
        area: Rect,
    ) -> Result<bool, LayoutError> {
        let root = self.root.as_mut().ok_or(LayoutError::UnknownPane(pane))?;
        let path = root.path_to(pane).ok_or(LayoutError::UnknownPane(pane))?;
        for depth in (0..path.len()).rev() {
            let Some((split, area)) = root.split_at(&path[..depth], area) else {
                continue;
            };
            if split.axis != towards.axis() {
                continue;
            }
            let share = by / area.length(split.axis);
            if share.is_finite() {
                let change = if towards.is_first() { -share } else { share };
                split.ratio = (split.ratio + change).clamp(*RATIOS.start(), *RATIOS.end());
            }
            self.zoomed = None;
            return Ok(true);
        }
        Ok(false)
    }

    /// Changes the pane numbers in place and shows all panes. No number may appear twice after it.
    pub(super) fn rename(&mut self, new: impl Fn(PaneId) -> PaneId) {
        if let Some(root) = &mut self.root {
            root.rename(&new);
        }
        self.zoomed = None;
    }

    /// The visible dividers, for drawing them and finding the one under the pointer. There are
    /// none while a pane is zoomed.
    pub fn dividers(&self, area: Rect) -> Vec<Divider> {
        let mut dividers = Vec::new();
        if let (Some(root), None) = (&self.root, self.zoomed) {
            root.collect_dividers(area, &mut dividers);
        }
        dividers
    }

    /// Puts a divider at `position` while the user drags it, leaving [`MIN_PANE`] to both sides.
    /// Without enough room for that, both sides get the same.
    pub fn drag_divider(
        &mut self,
        id: DividerId,
        position: f64,
        area: Rect,
    ) -> Result<(), LayoutError> {
        if self.zoomed.is_some() {
            return Err(LayoutError::UnknownDivider);
        }
        let split = self
            .root
            .as_mut()
            .and_then(|root| root.find_split(id, area));
        let (split, area) = split.ok_or(LayoutError::UnknownDivider)?;
        let length = area.length(split.axis);
        let start = if split.axis == Axis::Horizontal {
            area.left
        } else {
            area.top
        };
        let ratio = if length >= 2.0 * MIN_PANE {
            (position - start).clamp(MIN_PANE, length - MIN_PANE) / length
        } else {
            0.5
        };
        // Not for a position or an area that is no number or has no end.
        if ratio > 0.0 && ratio < 1.0 {
            split.ratio = ratio;
        }
        Ok(())
    }

    /// The area of every visible pane: all of them, or only the zoomed one.
    pub fn visible(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        match self.zoomed {
            Some(pane) => vec![(pane, area)],
            None => self.areas(area),
        }
    }

    /// The area of every pane, as if none was zoomed.
    pub fn areas(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        let mut areas = Vec::new();
        if let Some(root) = &self.root {
            root.collect_areas(area, &mut areas);
        }
        areas
    }

    /// The pane to focus when moving from `pane` in a direction. Among the panes that lie wholly
    /// on that side, it is the one whose top left corner is nearest. While a pane is zoomed, the
    /// answer is a hidden one: end the zoom before giving it the focus.
    pub fn neighbour(&self, pane: PaneId, side: Side) -> Option<PaneId> {
        // The real size of the window must not change the answer, so count rows and columns.
        let (columns, rows) = self.root.as_ref()?.grid();
        let areas = self.areas(Rect::new(columns, rows));
        let from = areas.iter().find(|(p, _)| *p == pane)?.1;
        let distance = |r: &Rect| (r.left - from.left).hypot(r.top - from.top);
        areas
            .into_iter()
            .filter(|(p, r)| {
                *p != pane
                    && match side {
                        Side::Left => r.right <= from.left,
                        Side::Right => r.left >= from.right,
                        Side::Top => r.bottom <= from.top,
                        Side::Bottom => r.top >= from.bottom,
                    }
            })
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .map(|(p, _)| p)
    }
}

impl Node {
    fn collect(&self, panes: &mut Vec<PaneId>) {
        match self {
            Node::Pane(pane) => panes.push(*pane),
            Node::Split(split) => {
                split.first.collect(panes);
                split.second.collect(panes);
            }
        }
    }

    fn rename(&mut self, new: &impl Fn(PaneId) -> PaneId) {
        match self {
            Node::Pane(pane) => *pane = new(*pane),
            Node::Split(split) => {
                split.first.rename(new);
                split.second.rename(new);
            }
        }
    }

    fn contains(&self, pane: PaneId) -> bool {
        match self {
            Node::Pane(p) => *p == pane,
            Node::Split(split) => split.first.contains(pane) || split.second.contains(pane),
        }
    }

    fn find_mut(&mut self, pane: PaneId) -> Option<&mut Node> {
        match self {
            Node::Pane(p) if *p == pane => Some(self),
            Node::Pane(_) => None,
            Node::Split(split) => {
                let Split { first, second, .. } = &mut **split;
                first.find_mut(pane).or_else(|| second.find_mut(pane))
            }
        }
    }

    fn without(self, pane: PaneId) -> Option<Node> {
        match self {
            Node::Pane(p) => (p != pane).then_some(self),
            Node::Split(split) => {
                let Split {
                    axis,
                    ratio,
                    first,
                    second,
                } = *split;
                match (first.without(pane), second.without(pane)) {
                    (Some(first), Some(second)) => Some(Node::Split(Box::new(Split {
                        axis,
                        ratio,
                        first,
                        second,
                    }))),
                    (rest, None) | (None, rest) => rest,
                }
            }
        }
    }

    /// The way to a pane: `false` for each first part, `true` for each second part.
    fn path_to(&self, pane: PaneId) -> Option<Vec<bool>> {
        match self {
            Node::Pane(p) => (*p == pane).then(Vec::new),
            Node::Split(split) => {
                let (second, mut path) = match split.first.path_to(pane) {
                    Some(path) => (false, path),
                    None => (true, split.second.path_to(pane)?),
                };
                path.insert(0, second);
                Some(path)
            }
        }
    }

    fn split_at(&mut self, path: &[bool], area: Rect) -> Option<(&mut Split, Rect)> {
        let Node::Split(split) = self else {
            return None;
        };
        let Some((second, rest)) = path.split_first() else {
            return Some((split, area));
        };
        let (first_area, second_area) = area.cut(split.axis, split.ratio);
        if *second {
            split.second.split_at(rest, second_area)
        } else {
            split.first.split_at(rest, first_area)
        }
    }

    /// How many panes share the room in one direction. A split the other way counts as one.
    fn weight(&self, axis: Axis) -> u32 {
        match self {
            Node::Split(split) if split.axis == axis => {
                split.first.weight(axis) + split.second.weight(axis)
            }
            _ => 1,
        }
    }

    fn equalize(&mut self) {
        if let Node::Split(split) = self {
            let first = f64::from(split.first.weight(split.axis));
            let second = f64::from(split.second.weight(split.axis));
            split.ratio = first / (first + second);
            split.first.equalize();
            split.second.equalize();
        }
    }

    /// The number of columns and rows.
    fn grid(&self) -> (f64, f64) {
        match self {
            Node::Pane(_) => (1.0, 1.0),
            Node::Split(split) => {
                let ((w1, h1), (w2, h2)) = (split.first.grid(), split.second.grid());
                match split.axis {
                    Axis::Horizontal => (w1 + w2, h1.max(h2)),
                    Axis::Vertical => (w1.max(w2), h1 + h2),
                }
            }
        }
    }

    fn collect_areas(&self, area: Rect, areas: &mut Vec<(PaneId, Rect)>) {
        match self {
            Node::Pane(pane) => areas.push((*pane, area)),
            Node::Split(split) => {
                let (first, second) = area.cut(split.axis, split.ratio);
                split.first.collect_areas(first, areas);
                split.second.collect_areas(second, areas);
            }
        }
    }

    fn collect_dividers(&self, area: Rect, dividers: &mut Vec<Divider>) {
        let Node::Split(split) = self else { return };
        let (first, second) = area.cut(split.axis, split.ratio);
        let position = if split.axis == Axis::Horizontal {
            first.right
        } else {
            first.bottom
        };
        dividers.push(Divider {
            id: split.id(),
            axis: split.axis,
            area,
            position,
        });
        split.first.collect_dividers(first, dividers);
        split.second.collect_dividers(second, dividers);
    }

    fn find_split(&mut self, id: DividerId, area: Rect) -> Option<(&mut Split, Rect)> {
        let Node::Split(split) = self else {
            return None;
        };
        if split.id() == id {
            return Some((split, area));
        }
        let (first_area, second_area) = area.cut(split.axis, split.ratio);
        let Split { first, second, .. } = &mut **split;
        first
            .find_split(id, first_area)
            .or_else(|| second.find_split(id, second_area))
    }

    fn first_pane(&self) -> PaneId {
        match self {
            Node::Pane(pane) => *pane,
            Node::Split(split) => split.first.first_pane(),
        }
    }

    fn last_pane(&self) -> PaneId {
        match self {
            Node::Pane(pane) => *pane,
            Node::Split(split) => split.second.last_pane(),
        }
    }
}

impl Split {
    fn id(&self) -> DividerId {
        DividerId {
            axis: self.axis,
            between: (self.first.last_pane(), self.second.first_pane()),
        }
    }
}
