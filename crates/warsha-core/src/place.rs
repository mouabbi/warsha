//! Where the window was, and where it opens next time.

use serde::{Deserialize, Serialize};

use crate::layout::Rect;

/// In logical pixels, which are larger on a screen with a larger scale.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// What Windows calls the screen.
    pub screen: Option<String>,
    /// From the corner of that screen.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// The window covers the screen. The rest is the size it goes back to.
    pub maximized: bool,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub name: Option<String>,
    pub all: Rect,
    /// Without the taskbar.
    pub free: Rect,
}

impl Place {
    /// `window` is a part of the same plane as the screen.
    pub fn new(window: Rect, screen: &Screen, maximized: bool) -> Self {
        Self {
            screen: screen.name.clone(),
            left: (window.left - screen.all.left) as f32,
            top: (window.top - screen.all.top) as f32,
            width: window.width() as f32,
            height: window.height() as f32,
            maximized,
        }
    }

    /// Whether a window can be there. JSON can also say numbers that are too large.
    pub fn makes_sense(&self) -> bool {
        let numbers = [self.left, self.top, self.width, self.height];
        numbers.iter().all(|n| n.is_finite()) && self.width > 0.0 && self.height > 0.0
    }

    /// The screen to use, as its place in the list, and the window on it: all of it can be seen.
    /// When its screen is gone, it opens in the middle of the first one. `None` without a screen,
    /// or when the place makes no sense.
    pub fn on(&self, screens: &[Screen], smallest: (f64, f64)) -> Option<(usize, Rect)> {
        if !self.makes_sense() {
            return None;
        }
        let same = (self.screen.as_ref())
            .and_then(|name| screens.iter().position(|s| s.name.as_ref() == Some(name)));
        let at = same.unwrap_or(0);
        let Screen { all, free, .. } = screens.get(at)?;
        let width = f64::from(self.width).max(smallest.0).min(free.width());
        let height = f64::from(self.height).max(smallest.1).min(free.height());
        let (left, top) = if same.is_some() {
            (
                all.left + f64::from(self.left),
                all.top + f64::from(self.top),
            )
        } else {
            (
                free.left + (free.width() - width) / 2.0,
                free.top + (free.height() - height) / 2.0,
            )
        };
        let left = left.min(free.right - width).max(free.left);
        let top = top.min(free.bottom - height).max(free.top);
        let window = Rect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        Some((at, window))
    }
}
