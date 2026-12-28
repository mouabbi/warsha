//! The list of workspaces and their terminals at the left.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, DragMoveEvent, Empty, FontWeight, Pixels, Role, SharedString,
    Stateful, Window, div, linear_color_stop, linear_gradient, px,
};
use warsha_core::layout::PaneId;

use super::{MARGIN, NewWorkspace, Workbench};
use crate::ui::{Colors, icon, icon_button};

pub const WIDTH: f32 = 228.0;
const SMALLEST: f32 = 170.0;
/// Between the sidebar and the terminals. The pointer can take it to change the width.
pub const GAP: f32 = 10.0;
const ROW: f32 = 28.0;
const INDENT: f32 = 16.0;

/// Being dragged: the edge of the sidebar.
pub struct Edge;

/// At most 28% of the window, but never too narrow to read.
pub fn width(wanted: f32, window: Pixels) -> f32 {
    wanted.clamp(SMALLEST, (f32::from(window) * 0.28).max(SMALLEST))
}

impl Workbench {
    pub(super) fn sidebar(&self, width: f32, colors: Colors, cx: &mut Context<Self>) -> Div {
        let mut rows = Vec::new();
        for (at, space) in self.spaces.iter().enumerate() {
            rows.push(self.space_row(at, colors, cx));
            for pane in space.layout.panes() {
                rows.push(self.pane_row(pane, colors, cx));
            }
        }
        div()
            .flex()
            .flex_none()
            .h_full()
            .w(px(width))
            .flex_col()
            .overflow_hidden()
            .rounded(px(18.0))
            .border_1()
            .border_color(colors.text.opacity(0.10))
            // Lighter at the top, as if light fell on it.
            .bg(linear_gradient(
                180.0,
                linear_color_stop(colors.text.opacity(0.075), 0.0),
                linear_color_stop(colors.text.opacity(0.03), 1.0),
            ))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(46.0))
                    .pl(px(14.0))
                    .pr(px(8.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Workspaces"),
                    )
                    .child(
                        icon_button(
                            "add workspace",
                            "plus",
                            28.0,
                            "New workspace (Ctrl+Shift+T)",
                            colors,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.new_workspace(&NewWorkspace, window, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(22.0))
                    .px(px(14.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .child("Open"),
            )
            .child(
                div()
                    .id("workspaces")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .px(px(8.0))
                    .pb(px(8.0))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn space_row(&self, at: usize, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let space = &self.spaces[at];
        let is_current = at == self.current;
        let active = space.active;
        row(
            ("workspace", space.number),
            format!("Workspace {}", space.number),
        )
        .hover(|style| style.bg(colors.text.opacity(0.06)))
        .on_click(cx.listener(move |this, _, window, cx| this.focus(active, window, cx)))
        .child(icon("folder", 16.0, colors.folder))
        .child(
            name(format!("Workspace {}", space.number))
                .when(is_current, |name| name.font_weight(FontWeight::SEMIBOLD)),
        )
        .into_any_element()
    }

    fn pane_row(&self, pane: PaneId, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(terminal) = self.terminals.get(&pane) else {
            return Empty.into_any_element();
        };
        let title = SharedString::from(terminal.read(cx).title());
        let is_active = pane == self.space().active;
        let group = format!("row {}", pane.0);
        let close = icon_button(("end", pane.0), "x", 20.0, "Close (Ctrl+Shift+W)", colors)
            .on_click(cx.listener(move |this, _, window, cx| {
                // Not also a click on the row.
                cx.stop_propagation();
                this.ask_to_close(pane, window, cx);
            }));
        row(("terminal", pane.0), title.clone())
            .group(group.clone())
            .ml(px(INDENT))
            .when(is_active, |row| {
                row.bg(colors.accent.opacity(0.20))
                    .border_color(colors.accent.opacity(0.28))
            })
            .when(!is_active, |row| {
                row.hover(|style| style.bg(colors.text.opacity(0.06)))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.focus(pane, window, cx)))
            .child(icon("square-terminal", 16.0, colors.shell))
            .child(name(title))
            .child(
                div()
                    .flex_none()
                    .invisible()
                    .group_hover(group, |style| style.visible())
                    .child(close),
            )
            .into_any_element()
    }

    /// The room beside the sidebar.
    pub(super) fn sidebar_edge(&self, colors: Colors) -> Stateful<Div> {
        div()
            .id("sidebar edge")
            .flex_none()
            .h_full()
            .w(px(GAP))
            .px(px(4.0))
            .cursor_col_resize()
            .group("sidebar edge")
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .group_hover("sidebar edge", |style| style.bg(colors.accent.opacity(0.5))),
            )
            .on_drag(Edge, |_, _, _, cx| cx.new(|_| Empty))
    }

    pub(super) fn drag_edge(
        &mut self,
        event: &DragMoveEvent<Edge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = f32::from(event.event.position.x) - MARGIN;
        self.sidebar_width = width(wanted, window.viewport_size().width);
        cx.notify();
    }
}

fn row(id: (&'static str, u64), label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(ROW))
        .px(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .text_size(px(12.5))
}

fn name(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}
