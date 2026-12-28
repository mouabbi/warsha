//! The inside of the window: the top bar, and the terminal below it.

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, Entity, FontWeight, Hsla, Render, Role, Window, WindowControlArea, black, div,
    px, rgb,
};
use warsha_core::APP_NAME;
use warsha_session::local::Program;

use crate::terminal::Terminal;
use crate::ui::{Colors, icon};

const TOP_BAR: f32 = 48.0;

pub struct Workbench {
    terminal: Entity<Terminal>,
}

impl Workbench {
    pub fn new(program: Program, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            terminal: cx.new(|cx| Terminal::new(program, window, cx)),
        }
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::get(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_size(px(13.0))
            .child(top_bar(window, colors))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(12.0))
                    .pb(px(12.0))
                    .child(self.terminal.clone()),
            )
    }
}

fn top_bar(window: &Window, colors: Colors) -> Div {
    div()
        .relative()
        .flex_none()
        .h(px(TOP_BAR))
        // Behind the buttons, which cover it. Windows moves and snaps the window from here, and a
        // double click makes it large.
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
                .child(window_buttons(window, colors))
                .child(
                    div()
                        .pl(px(8.0))
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(APP_NAME),
                ),
        )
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
