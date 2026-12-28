//! The inside of the window: the top bar, the sidebar, and the terminals side by side.

mod sidebar;

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, DragMoveEvent, Empty, Entity, Focusable, FontWeight, Hsla,
    KeyBinding, MouseButton, PromptLevel, Render, Role, Window, WindowControlArea, black, div, px,
    rgb,
};
use warsha_core::APP_NAME;
use warsha_core::layout::{
    Axis, Divider, DividerId, Layout, MAX_PANES, MIN_PANE, PaneId, Rect, Side,
};
use warsha_session::local::Program;

use crate::terminal::Terminal;
use crate::ui::{Colors, button_group, icon, icon_button};

const TOP_BAR: f32 = 48.0;
/// Around the terminals.
const MARGIN: f32 = 12.0;
const HEADER: f32 = 30.0;
const CONTEXT: &str = "Workbench";

gpui_kit::actions!(
    warsha,
    [
        NewWorkspace,
        ToggleSidebar,
        SplitRight,
        SplitBelow,
        CloseTerminal,
        ZoomPane,
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
    ]
);

pub fn init(cx: &mut App) {
    let on = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-t", NewWorkspace, on),
        KeyBinding::new("ctrl-shift-l", ToggleSidebar, on),
        KeyBinding::new("ctrl-shift-d", SplitRight, on),
        KeyBinding::new("ctrl-shift-s", SplitBelow, on),
        KeyBinding::new("ctrl-shift-w", CloseTerminal, on),
        KeyBinding::new("ctrl-shift-enter", ZoomPane, on),
        KeyBinding::new("alt-left", FocusLeft, on),
        KeyBinding::new("alt-right", FocusRight, on),
        KeyBinding::new("alt-up", FocusUp, on),
        KeyBinding::new("alt-down", FocusDown, on),
    ]);
}

/// A layout of terminals. The sidebar shows it as one group.
struct Space {
    /// Part of its name. It never changes.
    number: u64,
    layout: Layout,
    /// The terminal that has the focus while the workspace is shown.
    active: PaneId,
}

pub struct Workbench {
    /// What a new terminal runs.
    program: Program,
    /// Never empty while the window is open.
    spaces: Vec<Space>,
    /// The place in `spaces` of the one shown.
    current: usize,
    terminals: HashMap<PaneId, Entity<Terminal>>,
    /// The next number for a pane, and for a workspace.
    next: u64,
    next_space: u64,
    has_sidebar: bool,
    sidebar_width: f32,
    /// The size of the place for the terminals in the last picture.
    area: Rect,
}

impl Workbench {
    /// `first` runs in the first terminal, and `program` in all that come later.
    pub fn new(
        first: Program,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let active = PaneId(1);
        let terminal = cx.new(|cx| Terminal::new(first, window, cx));
        Self {
            program,
            spaces: vec![Space {
                number: 1,
                layout: Layout::new(active),
                active,
            }],
            current: 0,
            terminals: HashMap::from([(active, terminal)]),
            next: 2,
            next_space: 2,
            has_sidebar: true,
            sidebar_width: sidebar::WIDTH,
            area: Rect::new(0.0, 0.0),
        }
    }

    fn space(&self) -> &Space {
        &self.spaces[self.current]
    }

    fn space_of(&self, pane: PaneId) -> Option<usize> {
        let mut spaces = self.spaces.iter();
        spaces.position(|space| space.layout.contains(pane))
    }

    /// Starts a terminal, which takes the focus.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) -> PaneId {
        let pane = PaneId(self.next);
        self.next += 1;
        let program = self.program.clone();
        let terminal = cx.new(|cx| Terminal::new(program, window, cx));
        self.terminals.insert(pane, terminal);
        cx.notify();
        pane
    }

    fn new_workspace(&mut self, _: &NewWorkspace, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.start(window, cx);
        self.spaces.push(Space {
            number: self.next_space,
            layout: Layout::new(active),
            active,
        });
        self.next_space += 1;
        self.current = self.spaces.len() - 1;
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.has_sidebar = !self.has_sidebar;
        cx.notify();
    }

    /// Only in the workspace shown.
    fn split(&mut self, pane: PaneId, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let areas = self.space().layout.areas(self.area);
        let room = areas.iter().find(|(p, _)| *p == pane).map(|(_, area)| {
            if side.axis() == Axis::Horizontal {
                area.width()
            } else {
                area.height()
            }
        });
        // Two parts that nobody can read are of no use.
        if room.is_none_or(|room| room < 2.0 * MIN_PANE) || areas.len() >= MAX_PANES {
            return;
        }
        let new = self.start(window, cx);
        let space = &mut self.spaces[self.current];
        if space.layout.split(pane, new, side).is_ok() {
            space.active = new;
        }
    }

    /// Asks first when a program would end.
    fn ask_to_close(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminals.get(&pane) else {
            return;
        };
        let terminal = terminal.read(cx);
        if !terminal.is_running() {
            return self.close(pane, window, cx);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Close \"{}\"?", terminal.title()),
            Some("Everything that runs in this terminal ends."),
            &["Close", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                let _ = this.update_in(cx, |this, window, cx| this.close(pane, window, cx));
            }
        })
        .detach();
    }

    fn close(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.space_of(pane) else {
            return;
        };
        let was_shown = self.space().active;
        let space = &mut self.spaces[at];
        match space.layout.close(pane) {
            Ok(Some(next)) if space.active == pane => space.active = next,
            Ok(Some(_)) => {}
            Ok(None) => {
                self.spaces.remove(at);
                if self.current > at || self.current == self.spaces.len() {
                    self.current = self.current.saturating_sub(1);
                }
            }
            Err(_) => return,
        }
        self.terminals.remove(&pane);
        if self.spaces.is_empty() {
            return window.remove_window();
        }
        if was_shown == pane {
            self.focus(self.space().active, window, cx);
        }
        cx.notify();
    }

    /// Shows the workspace of this terminal too.
    fn focus(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(terminal), Some(at)) = (self.terminals.get(&pane), self.space_of(pane)) else {
            return;
        };
        let focus = terminal.read(cx).focus_handle(cx);
        self.current = at;
        let space = &mut self.spaces[at];
        if let Some(zoomed) = space.layout.zoomed()
            && zoomed != pane
        {
            // It would stay hidden.
            let _ = space.layout.toggle_zoom(zoomed);
        }
        space.active = pane;
        window.focus(&focus, cx);
        cx.notify();
    }

    fn zoom(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let layout = &mut self.spaces[self.current].layout;
        if layout.toggle_zoom(pane).is_ok() {
            self.focus(pane, window, cx);
        }
    }

    /// Without a terminal on that side, the key goes to the program.
    fn move_focus(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.space();
        match space.layout.neighbour(space.active, side) {
            Some(next) => self.focus(next, window, cx),
            None => cx.propagate(),
        }
    }

    fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerId>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = *event.drag(cx);
        let place = event.event.position - event.bounds.origin;
        let layout = &mut self.spaces[self.current].layout;
        let mut dividers = layout.dividers(self.area).into_iter();
        let Some(divider) = dividers.find(|divider| divider.id == id) else {
            return;
        };
        let position = match divider.axis {
            Axis::Horizontal => place.x,
            Axis::Vertical => place.y,
        };
        let position = f64::from(f32::from(position));
        if layout.drag_divider(id, position, self.area).is_ok() {
            cx.notify();
        }
    }

    fn panes(&self, colors: Colors, cx: &mut Context<Self>) -> Div {
        let panes: Vec<_> = self.space().layout.visible(self.area);
        let is_split = self.space().layout.panes().len() > 1;
        let panes = panes
            .into_iter()
            .map(|(pane, area)| place(area).child(self.pane(pane, is_split, colors, cx)));
        let panes: Vec<_> = panes.collect();
        let dividers = self.space().layout.dividers(self.area).into_iter();
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .on_drag_move(cx.listener(Self::drag_divider))
            .children(panes)
            .children(dividers.map(|divider| draw_divider(&divider, colors)))
    }

    fn pane(
        &self,
        pane: PaneId,
        is_split: bool,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(terminal) = self.terminals.get(&pane) else {
            return Empty.into_any_element();
        };
        let title = terminal.read(cx).title();
        let is_active = pane == self.space().active;
        let is_zoomed = self.space().layout.zoomed() == Some(pane);
        let (zoom_icon, zoom_label) = if is_zoomed {
            ("minimize-2", "Show all terminals (Ctrl+Shift+Enter)")
        } else {
            ("maximize-2", "Fill the window (Ctrl+Shift+Enter)")
        };
        let group = format!("pane {}", pane.0);
        let button =
            |id: &'static str, name, label| icon_button((id, pane.0), name, 22.0, label, colors);
        let buttons = div()
            .flex()
            .flex_none()
            .when(!is_active, |buttons| {
                let hovered = group.clone();
                buttons
                    .invisible()
                    .group_hover(hovered, |style| style.visible())
            })
            .child(
                button("right", "columns-2", "Split right (Ctrl+Shift+D)").on_click(cx.listener(
                    move |this, _, window, cx| this.split(pane, Side::Right, window, cx),
                )),
            )
            .child(
                button("below", "rows-2", "Split below (Ctrl+Shift+S)").on_click(cx.listener(
                    move |this, _, window, cx| this.split(pane, Side::Bottom, window, cx),
                )),
            )
            .when(is_split, |buttons| {
                buttons.child(
                    button("zoom", zoom_icon, zoom_label).on_click(
                        cx.listener(move |this, _, window, cx| this.zoom(pane, window, cx)),
                    ),
                )
            })
            .child(button("close", "x", "Close (Ctrl+Shift+W)").on_click(
                cx.listener(move |this, _, window, cx| this.ask_to_close(pane, window, cx)),
            ));
        div()
            .group(group)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("header", pane.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.0))
                    .h(px(HEADER))
                    .pl(px(12.0))
                    .pr(px(6.0))
                    .text_size(px(12.0))
                    .when(is_split && is_active, |header| {
                        header.border_t_1().border_color(colors.accent)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| this.focus(pane, window, cx)),
                    )
                    .child(icon("square-terminal", 14.0, colors.shell))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if is_active { colors.text } else { colors.muted })
                            .child(title),
                    )
                    .child(buttons),
            )
            .child(div().flex_1().min_h_0().child(terminal.clone()))
            .into_any_element()
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::get(cx);
        let size = window.viewport_size();
        let length = |all: gpui_kit::Pixels, less: f32| f64::from((f32::from(all) - less).max(1.0));
        let sidebar_width = sidebar::width(self.sidebar_width, size.width);
        let beside = if self.has_sidebar {
            sidebar_width + sidebar::GAP
        } else {
            0.0
        };
        self.area = Rect::new(
            length(size.width, 2.0 * MARGIN + beside),
            length(size.height, TOP_BAR + MARGIN),
        );
        // A click can have moved the focus.
        let focused = self.space().layout.panes().into_iter().find(|pane| {
            let terminal = self.terminals.get(pane);
            terminal.is_some_and(|terminal| terminal.read(cx).focus_handle(cx).is_focused(window))
        });
        if let Some(focused) = focused {
            self.spaces[self.current].active = focused;
        }
        div()
            .key_context(CONTEXT)
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_size(px(13.0))
            .on_action(cx.listener(Self::new_workspace))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| {
                this.split(this.space().active, Side::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitBelow, window, cx| {
                this.split(this.space().active, Side::Bottom, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTerminal, window, cx| {
                this.ask_to_close(this.space().active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomPane, window, cx| {
                this.zoom(this.space().active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusLeft, window, cx| {
                this.move_focus(Side::Left, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusRight, window, cx| {
                this.move_focus(Side::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusUp, window, cx| {
                this.move_focus(Side::Top, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusDown, window, cx| {
                this.move_focus(Side::Bottom, window, cx);
            }))
            .child(self.top_bar(sidebar_width, window, colors, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .px(px(MARGIN))
                    .pb(px(MARGIN))
                    .on_drag_move(cx.listener(Self::drag_edge))
                    .when(self.has_sidebar, |row| {
                        row.child(self.sidebar(sidebar_width, colors, cx))
                            .child(self.sidebar_edge(colors))
                    })
                    .child(self.panes(colors, cx).flex_1().min_w_0()),
            )
    }
}

impl Workbench {
    fn top_bar(
        &self,
        sidebar_width: f32,
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let split = |side| {
            cx.listener(
                move |this: &mut Self, _: &gpui_kit::ClickEvent, window, cx| {
                    this.split(this.space().active, side, window, cx);
                },
            )
        };
        div()
            .relative()
            .flex_none()
            .h(px(TOP_BAR))
            // Behind the buttons, which cover it. Windows moves and snaps the window from here,
            // and a double click makes it large.
            .child(
                div()
                    .absolute()
                    .size_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .pl(px(12.0))
                    .pr(px(MARGIN))
                    .child(
                        // Ends in line with the sidebar.
                        div()
                            .flex()
                            .items_center()
                            .when(self.has_sidebar, |left| left.w(px(sidebar_width)))
                            .child(window_buttons(window, colors))
                            .child(
                                div()
                                    .flex_1()
                                    .pl(px(8.0))
                                    .pr(px(14.0))
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(APP_NAME),
                            )
                            .child(
                                button_group(colors).child(
                                    icon_button(
                                        "sidebar",
                                        "panel-left",
                                        28.0,
                                        "Show or hide the sidebar (Ctrl+Shift+L)",
                                        colors,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.toggle_sidebar(&ToggleSidebar, window, cx);
                                        },
                                    )),
                                ),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        button_group(colors)
                            .child(
                                icon_button(
                                    "split right",
                                    "columns-2",
                                    28.0,
                                    "Split right (Ctrl+Shift+D)",
                                    colors,
                                )
                                .on_click(split(Side::Right)),
                            )
                            .child(
                                icon_button(
                                    "split below",
                                    "rows-2",
                                    28.0,
                                    "Split below (Ctrl+Shift+S)",
                                    colors,
                                )
                                .on_click(split(Side::Bottom)),
                            )
                            .child(
                                icon_button(
                                    "new workspace",
                                    "plus",
                                    28.0,
                                    "New workspace (Ctrl+Shift+T)",
                                    colors,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.new_workspace(&NewWorkspace, window, cx);
                                    },
                                )),
                            ),
                    ),
            )
    }
}

fn place(area: Rect) -> Div {
    div()
        .absolute()
        .left(px(area.left as f32))
        .top(px(area.top as f32))
        .w(px(area.width() as f32))
        .h(px(area.height() as f32))
}

/// A thin line, with room around it for the pointer.
fn draw_divider(divider: &Divider, colors: Colors) -> impl IntoElement + use<> {
    const ROOM: f64 = 4.0;
    let (at, area) = (divider.position, divider.area);
    let is_beside = divider.axis == Axis::Horizontal;
    let area = if is_beside {
        Rect {
            left: at - ROOM,
            right: at + ROOM,
            ..area
        }
    } else {
        Rect {
            top: at - ROOM,
            bottom: at + ROOM,
            ..area
        }
    };
    let [first, second] = divider.id.panes();
    let line = div().bg(colors.line);
    place(area)
        .id(format!("divider {} {}", first.0, second.0))
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .hover(|style| style.bg(colors.accent.opacity(0.25)))
        .map(|room| {
            if is_beside {
                room.cursor_col_resize().child(line.w(px(1.0)).h_full())
            } else {
                room.cursor_row_resize().child(line.h(px(1.0)).w_full())
            }
        })
        .on_drag(divider.id, |_, _, _, cx| cx.new(|_| Empty))
}

/// The three round buttons at the left. Windows itself does the work, as for its own buttons.
fn window_buttons(window: &Window, colors: Colors) -> Div {
    let resting = (!window.is_window_active()).then(|| colors.text.opacity(0.2));
    let button = |id: &'static str, label, color: u32, sign, area| {
        let color: Hsla = rgb(color).into();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .window_control_area(area)
            .flex()
            .items_center()
            .justify_center()
            .w(px(21.0))
            .h(px(34.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(13.0))
                    .rounded_full()
                    .bg(resting.unwrap_or(color))
                    .group_hover(BUTTONS, move |style| style.bg(color))
                    .child(
                        div()
                            .invisible()
                            .group_hover(BUTTONS, |style| style.visible())
                            .child(icon(sign, 9.0, black().opacity(0.6))),
                    ),
            )
    };
    let large = if window.is_maximized() {
        "Restore"
    } else {
        "Maximize"
    };
    div()
        .group(BUTTONS)
        .occlude()
        .flex()
        .items_center()
        .child(button(
            "close",
            "Close",
            0xff5f57,
            "x",
            WindowControlArea::Close,
        ))
        .child(button(
            "minimize",
            "Minimize",
            0xfebc2e,
            "minus",
            WindowControlArea::Min,
        ))
        .child(button(
            "maximize",
            large,
            0x28c840,
            "maximize-2",
            WindowControlArea::Max,
        ))
}

const BUTTONS: &str = "window buttons";
