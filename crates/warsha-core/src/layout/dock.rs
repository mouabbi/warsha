use super::{Layout, LayoutError, PaneId, Rect, Side};

/// How near to an edge the pointer must be to split, as a share of the pane.
const EDGE: f64 = 0.25;

/// What dropping a pane on another one does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    /// The target is cut in two, and the dropped pane takes this side.
    Edge(Side),
    /// The two panes change places.
    Centre,
}

impl DropZone {
    /// The zone under the pointer, in the same coordinates as `pane`.
    pub fn at(x: f64, y: f64, pane: Rect) -> Self {
        let x = (x - pane.left) / pane.width();
        let y = (y - pane.top) / pane.height();
        // A pane without a size, or a pointer that is nowhere.
        if !x.is_finite() || !y.is_finite() {
            return Self::Centre;
        }
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let mut nearest = (Side::Left, x);
        for edge in [
            (Side::Right, 1.0 - x),
            (Side::Top, y),
            (Side::Bottom, 1.0 - y),
        ] {
            if edge.1 < nearest.1 {
                nearest = edge;
            }
        }
        if nearest.1 < EDGE {
            Self::Edge(nearest.0)
        } else {
            Self::Centre
        }
    }

    /// The part of the target that the dropped pane will take.
    pub fn preview(self, pane: Rect) -> Rect {
        let Self::Edge(side) = self else { return pane };
        let (first, second) = pane.cut(side.axis(), 0.5);
        if side.is_first() { first } else { second }
    }
}

impl Layout {
    /// Drops `pane` on `target`. `pane` can come from this layout or, on an edge, from another
    /// one. Panes that take no part keep their place.
    ///
    /// To change places with a pane of another layout, call [`Layout::replace`] on both.
    pub fn dock(
        &mut self,
        pane: PaneId,
        target: PaneId,
        zone: DropZone,
    ) -> Result<(), LayoutError> {
        if !self.contains(target) {
            return Err(LayoutError::UnknownPane(target));
        }
        let own = self.contains(pane);
        match zone {
            DropZone::Centre if !own => return Err(LayoutError::UnknownPane(pane)),
            _ if pane == target => {}
            DropZone::Centre => self.swap(pane, target),
            DropZone::Edge(side) => {
                if own {
                    self.close(pane)?;
                }
                self.split(target, pane, side)?;
            }
        }
        Ok(())
    }

    /// Puts `new` in the place of `old`, zoomed if `old` was.
    pub fn replace(&mut self, old: PaneId, new: PaneId) -> Result<(), LayoutError> {
        if self.contains(new) {
            return Err(LayoutError::DuplicatePane(new));
        }
        if !self.contains(old) {
            return Err(LayoutError::UnknownPane(old));
        }
        let change = |pane| if pane == old { new } else { pane };
        let zoomed = self.zoomed.map(change);
        self.rename(change);
        self.zoomed = zoomed;
        Ok(())
    }

    fn swap(&mut self, a: PaneId, b: PaneId) {
        self.rename(|pane| match pane {
            _ if pane == a => b,
            _ if pane == b => a,
            _ => pane,
        });
    }
}
