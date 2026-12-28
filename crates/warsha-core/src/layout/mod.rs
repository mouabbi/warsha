//! How the panes of a workspace share its area.
//!
//! The rules follow Govi's `SplitTree.swift`, MIT License; see NOTICE. A layout only knows pane
//! numbers. It never starts, moves or ends a program.

mod dock;
mod history;
mod saved;
mod tree;

pub use dock::DropZone;
pub use history::{History, Snapshot};
pub use tree::{Divider, DividerId, Layout, LayoutError};

/// Smallest width or height, in logical pixels, that dragging a divider leaves to each side.
pub const MIN_PANE: f64 = 120.0;

/// Far more than a screen can show. It limits how deep the tree gets, and so the stack it needs.
pub const MAX_PANES: usize = 500;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct PaneId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The direction in which a split places its two parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Side by side.
    Horizontal,
    /// One above the other.
    Vertical,
}

impl Side {
    pub fn axis(self) -> Axis {
        match self {
            Side::Left | Side::Right => Axis::Horizontal,
            Side::Top | Side::Bottom => Axis::Vertical,
        }
    }

    /// Whether this side comes first in its direction.
    pub(crate) fn is_first(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

/// A rectangle given by its edges. The edge between two panes is the same number in both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: height,
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    pub(crate) fn length(&self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.width(),
            Axis::Vertical => self.height(),
        }
    }

    /// Cuts in two, giving `ratio` of the length to the first part.
    fn cut(self, axis: Axis, ratio: f64) -> (Rect, Rect) {
        match axis {
            Axis::Horizontal => {
                let x = self.left + self.width() * ratio;
                (Rect { right: x, ..self }, Rect { left: x, ..self })
            }
            Axis::Vertical => {
                let y = self.top + self.height() * ratio;
                (Rect { bottom: y, ..self }, Rect { top: y, ..self })
            }
        }
    }
}
