//! The list of workspaces and their terminals at the left.

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, DragMoveEvent, Empty, FontWeight, MouseButton, Role,
    SharedString, Stateful, Window, div, linear_color_stop, linear_gradient, px,
};
use warsha_core::activity::State;
use warsha_core::commands::Command;
use warsha_core::layout::PaneId;
use warsha_core::spaces::{Space, sidebar_width};

use super::drag::{Chip, DraggedPane};
use super::{MARGIN, Workbench, label};
use crate::ui::{Colors, icon, icon_button};

pub const WIDTH: f32 = 228.0;
/// Between the sidebar and the terminals. The pointer can take it to change the width.
pub const GAP: f32 = 10.0;
const ROW: f32 = 28.0;
const INDENT: f32 = 16.0;

/// Being dragged: the edge of the sidebar.
pub struct Edge;

impl Workbench {
    pub(super) fn sidebar(&self, width: f32, colors: Colors, cx: &mut Context<Self>) -> Div {
        let mut rows = Vec::new();
        for space in self.spaces.list() {
            rows.push(self.space_row(space, colors, cx));
            if space.collapsed {
                continue;
            }
            for pane in space.layout.panes() {
                rows.push(self.pane_row(pane, space, colors, cx));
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
                            label(Command::NewWorkspace),
                            colors,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.new_workspace(window, cx);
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
                    .children(rows)
                    // Below the rows, a terminal gets a workspace of its own.
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(ROW))
                            .rounded(px(8.0))
                            .drag_over::<DraggedPane>(move |style, _, _, _| {
                                style.bg(colors.accent.opacity(0.14))
                            })
                            .on_drop(Self::drop_on(None, cx)),
                    ),
            )
    }

    fn space_row(&self, space: &Space, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let is_shown = self
            .spaces
            .shown()
            .is_some_and(|s| s.number == space.number);
        let active = space.active;
        let title = space.title();
        let number = space.number;
        let panes = space.layout.panes();
        let is_collapsed = space.collapsed;
        let states = panes.iter().filter_map(|pane| self.terminals.get(pane));
        let state = State::most_urgent(states.map(|terminal| terminal.read(cx).state()));
        let mut label_text = title.clone();
        if is_collapsed {
            label_text = match panes.len() {
                1 => format!("{title}, 1 terminal"),
                count => format!("{title}, {count} terminals"),
            };
            if let Some(name) = state_name(state) {
                label_text = format!("{label_text}, {name}");
            }
        }
        let row = row(("workspace", number), label_text).child(icon("folder", 16.0, colors.folder));
        if let Some(field) = self.draw_naming(space.number, cx) {
            return row.child(field).into_any_element();
        }
        let (arrow, arrow_label) = if is_collapsed {
            ("chevron-right", format!("Show the terminals of {title}"))
        } else {
            ("chevron-down", format!("Hide the terminals of {title}"))
        };
        let arrow = icon_button(("collapse", number), arrow, 20.0, arrow_label, colors).on_click(
            cx.listener(move |this, _, _, cx| {
                // Not also a click on the row.
                cx.stop_propagation();
                this.collapse(number, cx);
            }),
        );
        let group = format!("space {number}");
        row.group(group.clone())
            // Its terminal has no row that could show it.
            .when(is_collapsed && is_shown, |row| {
                row.bg(colors.accent.opacity(0.20))
                    .border_color(colors.accent.opacity(0.28))
            })
            .when(!(is_collapsed && is_shown), |row| {
                row.hover(|style| style.bg(colors.text.opacity(0.06)))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.focus(active, window, cx);
                if event.click_count() == 2 {
                    this.run(Command::RenameWorkspace, window, cx);
                }
            }))
            .drag_over::<DraggedPane>(move |style, _, _, _| style.bg(colors.accent.opacity(0.14)))
            .on_drop(Self::drop_on(Some(space.number), cx))
            .child(name(title).when(is_shown, |name| name.font_weight(FontWeight::SEMIBOLD)))
            .when(is_collapsed, |row| {
                row.child(folder_name(panes.len().to_string(), colors))
                    .children(mark(state, colors))
            })
            .child(
                div()
                    .flex_none()
                    .when(!is_collapsed, |arrow| {
                        arrow
                            .invisible()
                            .group_hover(group, |style| style.visible())
                    })
                    .child(arrow),
            )
            .context_menu(Self::space_menu(number, active, is_collapsed, cx))
            .into_any_element()
    }

    fn pane_row(
        &self,
        pane: PaneId,
        space: &Space,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(terminal) = self.terminals.get(&pane) else {
            return Empty.into_any_element();
        };
        let title = SharedString::from(terminal.read(cx).title());
        let folder = terminal.read(cx).folder_name();
        let state = terminal.read(cx).state();
        let mut label_text = with_folder(&title, folder.as_deref());
        if let Some(name) = state_name(state) {
            label_text = format!("{label_text}, {name}");
        }
        let is_active = self.spaces.active() == Some(pane);
        let is_split = space.layout.panes().len() > 1;
        let group = format!("row {}", pane.0);
        let close = icon_button(
            ("end", pane.0),
            "x",
            20.0,
            label(Command::CloseTerminal),
            colors,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            // Not also a click on the row.
            cx.stop_propagation();
            this.ask_to_close(pane, window, cx);
        }));
        row(("terminal", pane.0), label_text)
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
            .on_drag(
                DraggedPane {
                    pane,
                    title: title.clone(),
                },
                |dragged, offset, _, cx| cx.new(|_| Chip::new(dragged, offset)),
            )
            .drag_over::<DraggedPane>(move |style, _, _, _| style.bg(colors.accent.opacity(0.14)))
            .on_drop(Self::drop_on(Some(space.number), cx))
            .child(icon("square-terminal", 16.0, colors.shell))
            .child(name(title).min_w(px(40.0)))
            .children(folder.map(|folder| folder_name(folder, colors)))
            .children(mark(state, colors))
            .child(
                div()
                    .flex_none()
                    // It does not begin a drag of the row.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .invisible()
                    .group_hover(group, |style| style.visible())
                    .child(close),
            )
            .context_menu(Self::pane_menu(pane, is_split, cx))
            .into_any_element()
    }

    fn drop_on(
        workspace: Option<u64>,
        cx: &Context<Self>,
    ) -> impl Fn(&DraggedPane, &mut Window, &mut App) + use<> {
        let this = cx.entity().downgrade();
        move |dragged, window, cx| {
            // It only fails when the window is gone.
            let _ = this.update(cx, |this, cx| {
                this.drop_in_sidebar(dragged, workspace, window, cx);
            });
        }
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
        self.sidebar_width = sidebar_width(wanted, window.viewport_size().width.into());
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

pub fn state_name(state: State) -> Option<&'static str> {
    match state {
        State::Idle => None,
        State::Working => Some("working"),
        State::NeedsInput => Some("needs you"),
        State::Done => Some("done"),
        State::Error => Some("failed"),
    }
}

/// What the program is doing. Nothing when there is nothing to say.
pub fn mark(state: State, colors: Colors) -> Option<AnyElement> {
    let sign = |name, color| Some(icon(name, 14.0, color).into_any_element());
    match state {
        State::Idle => None,
        State::Working => {
            let dot = div().flex_none().size(px(6.0)).mx(px(4.0)).rounded_full();
            Some(dot.bg(colors.accent).into_any_element())
        }
        State::NeedsInput => sign("hand", colors.waits),
        State::Done => sign("circle-check", colors.done),
        State::Error => sign("triangle-alert", colors.error),
    }
}

/// Beside the title, so that several shells can be told apart.
pub fn folder_name(folder: String, colors: Colors) -> Div {
    div()
        // In a narrow pane it makes room for the buttons.
        .min_w_0()
        .max_w(px(90.0))
        .truncate()
        .text_size(px(11.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(colors.muted)
        .child(folder)
}

/// Both in one text, for the search and for a screen reader.
pub fn with_folder(title: &str, folder: Option<&str>) -> String {
    folder.map_or_else(|| title.to_owned(), |folder| format!("{title}, {folder}"))
}

fn name(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}
