//! Moving terminals with the mouse (SPEC.md, section 5.4). Their programs keep running.

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, DragMoveEvent, FontWeight, KeyDownEvent, Pixels, Point, SharedString, Window,
    div, px,
};
use warsha_core::layout::{DropZone, PaneId, Rect};

use super::{Workbench, place};
use crate::ui::{Colors, icon};

/// Being dragged: a terminal.
#[derive(Clone)]
pub struct DraggedPane {
    pub pane: PaneId,
    pub title: SharedString,
}

/// Where the dragged terminal would go.
#[derive(Clone, Copy, PartialEq)]
pub struct Target {
    pane: PaneId,
    zone: DropZone,
}

/// What follows the pointer.
pub struct Chip {
    title: SharedString,
    /// The pointer, seen from the corner of what the drag began on.
    offset: Point<Pixels>,
}

impl Chip {
    pub fn new(dragged: &DraggedPane, offset: Point<Pixels>) -> Self {
        Self {
            title: dragged.title.clone(),
            offset,
        }
    }
}

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::get(cx);
        // Beside the pointer, which stays free to see the target.
        div()
            .pl(self.offset.x + px(12.0))
            .pt(self.offset.y + px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .h(px(30.0))
                    .max_w(px(240.0))
                    .px(px(10.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(colors.text.opacity(0.16))
                    .bg(colors.surface)
                    .text_size(px(12.0))
                    .text_color(colors.text)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon("square-terminal", 14.0, colors.shell))
                    .child(div().min_w_0().truncate().child(self.title.clone())),
            )
    }
}

impl Workbench {
    /// The pointer moved with a terminal, over the terminals or beside them.
    pub(super) fn drag_pane(
        &mut self,
        event: &DragMoveEvent<DraggedPane>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).pane;
        let at = event.event.position - event.bounds.origin;
        let (x, y) = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
        let is_in = |area: &Rect| {
            (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
        };
        let panes = self.spaces.shown().map(|s| s.layout.visible(self.area));
        let mut panes = panes.unwrap_or_default().into_iter();
        let target = panes
            .find(|(pane, area)| *pane != dragged && is_in(area))
            .map(|(pane, area)| Target {
                pane,
                zone: DropZone::at(x, y, area),
            })
            // Nothing is shown where there is no room.
            .filter(|to| {
                let mut spaces = self.spaces.clone();
                spaces.dock(dragged, to.pane, to.zone, self.area)
            });
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    pub(super) fn drop_pane(
        &mut self,
        dragged: &DraggedPane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Target { pane, zone }) = self.target.take()
            && self.spaces.dock(dragged.pane, pane, zone, self.area)
        {
            self.focus(dragged.pane, window, cx);
        }
        cx.notify();
    }

    /// Dropped on a workspace of the sidebar, or with `None` beside them.
    pub(super) fn drop_in_sidebar(
        &mut self,
        dragged: &DraggedPane,
        workspace: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        let moved = match workspace {
            Some(number) => self.spaces.move_to(dragged.pane, number, self.area),
            None => self.spaces.move_to_new(dragged.pane),
        };
        if moved {
            self.focus(dragged.pane, window, cx);
        }
        cx.notify();
    }

    /// Escape ends a drag, and does not go to the program.
    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The window did not see Enter go up. Any later one must not close a terminal.
        if !event.is_held {
            self.on_release = None;
        }
        if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
            self.target = None;
            self.skip_held_key(cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Shows the place that the terminal would take.
    pub(super) fn draw_target(&self, colors: Colors, cx: &Context<Self>) -> Option<Div> {
        // A drag can end outside the window.
        let target = self.target.filter(|_| cx.has_active_drag())?;
        let panes = self.spaces.shown()?.layout.visible(self.area);
        let (_, area) = panes.into_iter().find(|(pane, _)| *pane == target.pane)?;
        let area = target.zone.preview(area);
        const INSET: f64 = 3.0;
        let area = Rect {
            left: area.left + INSET,
            top: area.top + INSET,
            right: area.right - INSET,
            bottom: area.bottom - INSET,
        };
        Some(
            place(area)
                .rounded(px(5.0))
                .border(px(1.5))
                .border_color(colors.accent.opacity(0.85))
                .bg(colors.accent.opacity(0.14)),
        )
    }
}
