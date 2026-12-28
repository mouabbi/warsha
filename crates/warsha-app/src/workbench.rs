//! The inside of the window: the top bar, and the terminals side by side below it.

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{
    AccessibleAction, AnyElement, App, Context, Div, DragMoveEvent, Empty, Entity, Focusable,
    FontWeight, Hsla, KeyBinding, MouseButton, PromptLevel, Render, Role, Window,
    WindowControlArea, black, div, px, rgb,
};
use warsha_core::APP_NAME;
use warsha_core::layout::{Axis, Divider, DividerId, Layout, MIN_PANE, PaneId, Rect, Side};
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

pub struct Workbench {
    /// What a new terminal runs.
    program: Program,
    layout: Layout,
    terminals: HashMap<PaneId, Entity<Terminal>>,
    active: PaneId,
    next: u64,
    /// The size of the place for the terminals in the last picture.
    area: Rect,
    /// The question before closing the window is on the screen.
    is_asking: bool,
}

impl Workbench {
    /// `first` runs in the first terminal, and `program` in all that come later.
    pub fn new(
        first: Program,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            // `true` when the window has no content any more.
            let answer = this.update(cx, |this, cx| this.may_close_window(window, cx));
            answer.unwrap_or(true)
        });
        let active = PaneId(1);
        let terminal = cx.new(|cx| Terminal::new(first, window, cx));
        Self {
            program,
            layout: Layout::new(active),
            terminals: HashMap::from([(active, terminal)]),
            active,
            next: 2,
            area: Rect::new(0.0, 0.0),
            is_asking: false,
        }
    }

    fn split(&mut self, pane: PaneId, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let areas = self.layout.areas(self.area);
        let room = areas.iter().find(|(p, _)| *p == pane).map(|(_, area)| {
            if side.axis() == Axis::Horizontal {
                area.width()
            } else {
                area.height()
            }
        });
        let new = PaneId(self.next);
        // Two parts that nobody can read are of no use.
        if room.is_none_or(|room| room < 2.0 * MIN_PANE)
            || self.layout.split(pane, new, side).is_err()
        {
            return;
        }
        self.next += 1;
        let program = self.program.clone();
        // It takes the focus.
        let terminal = cx.new(|cx| Terminal::new(program, window, cx));
        self.terminals.insert(new, terminal);
        self.active = new;
        cx.notify();
    }

    /// Whether the window can close now. When programs would end, it asks, and closes later.
    fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let terminals = self.terminals.values();
        let running = terminals.filter(|t| t.read(cx).is_running()).count();
        if running == 0 {
            return true;
        }
        if self.is_asking {
            return false;
        }
        self.is_asking = true;
        let question = if running == 1 {
            format!("Close {APP_NAME}? 1 terminal is running.")
        } else {
            format!("Close {APP_NAME}? {running} terminals are running.")
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some("Everything that runs in them ends."),
            &["Close", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let is_yes = matches!(answer.await, Ok(0));
            let _ = this.update_in(cx, |this, window, _| {
                this.is_asking = false;
                if is_yes {
                    window.remove_window();
                }
            });
        })
        .detach();
        false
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
        let Ok(next) = self.layout.close(pane) else {
            return;
        };
        self.terminals.remove(&pane);
        let Some(next) = next else {
            return window.remove_window();
        };
        if self.active == pane || !self.layout.contains(self.active) {
            self.focus(next, window, cx);
        }
        cx.notify();
    }

    fn focus(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminals.get(&pane) else {
            return;
        };
        self.active = pane;
        let focus = terminal.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn zoom(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout.toggle_zoom(pane).is_ok() {
            self.focus(pane, window, cx);
        }
    }

    /// Without a terminal on that side, the key goes to the program.
    fn move_focus(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.layout.neighbour(self.active, side) else {
            return cx.propagate();
        };
        if self.layout.zoomed().is_some() {
            let _ = self.layout.toggle_zoom(self.active);
        }
        self.focus(next, window, cx);
    }

    fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerId>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = *event.drag(cx);
        let place = event.event.position - event.bounds.origin;
        let mut dividers = self.layout.dividers(self.area).into_iter();
        let Some(divider) = dividers.find(|divider| divider.id == id) else {
            return;
        };
        let position = match divider.axis {
            Axis::Horizontal => place.x,
            Axis::Vertical => place.y,
        };
        let position = f64::from(f32::from(position));
        if self.layout.drag_divider(id, position, self.area).is_ok() {
            cx.notify();
        }
    }

    fn panes(&self, colors: Colors, cx: &mut Context<Self>) -> Div {
        let panes: Vec<_> = self.layout.visible(self.area);
        let is_split = self.layout.panes().len() > 1;
        let panes = panes
            .into_iter()
            .map(|(pane, area)| place(area).child(self.pane(pane, is_split, colors, cx)));
        let panes: Vec<_> = panes.collect();
        let dividers = self.layout.dividers(self.area).into_iter();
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
        let is_active = pane == self.active;
        let is_zoomed = self.layout.zoomed() == Some(pane);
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
                        // Over the header, so that its text stays in line with the others.
                        let line = div().absolute().top_0().left_0().w_full().h(px(1.0));
                        header.relative().child(line.bg(colors.accent))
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
        self.area = Rect::new(
            length(size.width, 2.0 * MARGIN),
            length(size.height, TOP_BAR + MARGIN),
        );
        // A click can have moved the focus.
        let focused = self.layout.panes().into_iter().find(|pane| {
            let terminal = self.terminals.get(pane);
            terminal.is_some_and(|terminal| terminal.read(cx).focus_handle(cx).is_focused(window))
        });
        self.active = focused.unwrap_or(self.active);
        div()
            .key_context(CONTEXT)
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_size(px(13.0))
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| {
                this.split(this.active, Side::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitBelow, window, cx| {
                this.split(this.active, Side::Bottom, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTerminal, window, cx| {
                this.ask_to_close(this.active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomPane, window, cx| {
                this.zoom(this.active, window, cx);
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
            .child(self.top_bar(window, colors, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(MARGIN))
                    .pb(px(MARGIN))
                    .child(self.panes(colors, cx)),
            )
    }
}

impl Workbench {
    fn top_bar(&self, window: &Window, colors: Colors, cx: &mut Context<Self>) -> Div {
        let split = |side| {
            cx.listener(
                move |this: &mut Self, _: &gpui_kit::ClickEvent, window, cx| {
                    this.split(this.active, side, window, cx);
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
                    .child(window_buttons(window, colors, cx))
                    .child(
                        div()
                            .pl(px(8.0))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(APP_NAME),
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
fn window_buttons(window: &Window, colors: Colors, cx: &mut Context<Workbench>) -> Div {
    let this = cx.entity().downgrade();
    let resting = (!window.is_window_active()).then(|| colors.text.opacity(0.2));
    let button = |id: &'static str, label, color: u32, sign, area| {
        let color: Hsla = rgb(color).into();
        let this = this.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .window_control_area(area)
            // A screen reader does not use the pointer, so Windows would not see it.
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                WindowControlArea::Close => {
                    let answer = this.update(cx, |this, cx| this.may_close_window(window, cx));
                    if answer.unwrap_or(true) {
                        window.remove_window();
                    }
                }
                WindowControlArea::Drag => {}
            })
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
