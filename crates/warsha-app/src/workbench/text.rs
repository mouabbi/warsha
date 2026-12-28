//! The part of the settings about the text in terminals.

use std::ops::RangeInclusive;

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, FontWeight, Role, SharedString, Stateful, Toggled, Window, div, font, px,
};
use warsha_core::commands::Command;
use warsha_core::settings::{
    CursorShape, FONT_SIZES, LINE_HEIGHTS, PADDINGS, Terminal, may_be_monospace, step_font,
};

use super::Workbench;
use crate::config::Config;
use crate::ui::{Colors, icon_button};

const CURSORS: [(CursorShape, &str); 3] = [
    (CursorShape::Bar, "Bar"),
    (CursorShape::Block, "Block"),
    (CursorShape::Underline, "Underline"),
];

impl Workbench {
    /// Changes the settings, and all terminals with them.
    pub(super) fn change_terminals(
        &mut self,
        change: impl Fn(&mut Terminal) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        Config::set_terminal(change, cx);
        for terminal in self.terminals.values() {
            terminal.update(cx, |terminal, cx| terminal.apply_settings(cx));
        }
        cx.notify();
    }

    pub(super) fn step_text(&mut self, by: i16, cx: &mut Context<Self>) {
        let size = stepped(Config::terminal(cx).font_size, by, &FONT_SIZES);
        self.change_terminals(move |terminal| terminal.font_size = size, cx);
    }

    fn step_font(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(gallery) = &self.gallery else {
            return;
        };
        if let Some(font) = step_font(&gallery.fonts, &Config::terminal(cx).font, by) {
            self.change_terminals(move |terminal| terminal.font.clone_from(&font), cx);
        }
    }

    fn step_padding(&mut self, by: i16, cx: &mut Context<Self>) {
        let padding = stepped(Config::terminal(cx).padding, by, &PADDINGS);
        self.change_terminals(move |terminal| terminal.padding = padding, cx);
    }

    fn step_lines(&mut self, by: i16, cx: &mut Context<Self>) {
        let height = stepped(Config::terminal(cx).line_height, by, &LINE_HEIGHTS);
        self.change_terminals(move |terminal| terminal.line_height = height, cx);
    }

    pub(super) fn text_settings(colors: Colors, cx: &mut Context<Self>) -> Div {
        let settings = Config::terminal(cx);
        let (size, padding) = (settings.font_size, settings.padding);
        let line_height = settings.line_height;
        let (shape, ligatures) = (settings.cursor, settings.ligatures);
        let (blinks, is_thicker) = (settings.cursor_blinks, settings.thicker_text);
        let step = |id, name, label: String| icon_button(id, name, 24.0, label, colors);
        let keys = |command: Command| format!("{} ({})", command.title(), command.shown_keys());
        let size = stepper(
            step("smaller text", "minus", keys(Command::SmallerText))
                .on_click(cx.listener(|this, _, _, cx| this.step_text(-1, cx))),
            size,
            step("larger text", "plus", keys(Command::LargerText))
                .on_click(cx.listener(|this, _, _, cx| this.step_text(1, cx))),
        );
        let line_height = stepper(
            step("lower lines", "minus", "Lower lines".into())
                .on_click(cx.listener(|this, _, _, cx| this.step_lines(-2, cx))),
            line_height,
            step("higher lines", "plus", "Higher lines".into())
                .on_click(cx.listener(|this, _, _, cx| this.step_lines(2, cx))),
        );
        let padding = stepper(
            step("less space", "minus", "Less space".into())
                .on_click(cx.listener(|this, _, _, cx| this.step_padding(-2, cx))),
            padding,
            step("more space", "plus", "More space".into())
                .on_click(cx.listener(|this, _, _, cx| this.step_padding(2, cx))),
        );
        let font = settings.font.clone();
        let font = div()
            .flex()
            .items_center()
            .child(
                step("font before", "chevron-left", "Previous font".into())
                    .on_click(cx.listener(|this, _, _, cx| this.step_font(-1, cx))),
            )
            .child(
                div()
                    .w(px(170.0))
                    .text_center()
                    .truncate()
                    .font_family(font.clone())
                    .child(font),
            )
            .child(
                step("font after", "chevron-right", "Next font".into())
                    .on_click(cx.listener(|this, _, _, cx| this.step_font(1, cx))),
            );
        let cursors = CURSORS.map(|(cursor, name)| {
            choice(name, format!("Cursor: {name}"), cursor == shape, colors).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.change_terminals(move |terminal| terminal.cursor = cursor, cx);
                },
            ))
        });
        let switch = |setting: &str, is_on: bool, change: fn(&mut Terminal, bool)| {
            let answers = [(false, "Off"), (true, "On")].map(|(on, name)| {
                let label = format!("{setting}: {name}");
                choice(name, label, on == is_on, colors).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.change_terminals(move |terminal| change(terminal, on), cx);
                    },
                ))
            });
            choices(colors).children(answers)
        };
        let blinks = switch("Blinking cursor", blinks, |terminal, on| {
            terminal.cursor_blinks = on;
        });
        let thicker = switch("Thicker text", is_thicker, |terminal, on| {
            terminal.thicker_text = on;
        });
        let joined = switch("Join signs such as !=", ligatures, |terminal, on| {
            terminal.ligatures = on;
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(6.0))
            .border_t_1()
            .border_color(colors.line)
            .child(row("Font", font))
            .child(row("Text size", size))
            .child(row("Extra line height, in percent", line_height))
            .child(row("Space around the text", padding))
            .child(row("Cursor", choices(colors).children(cursors)))
            .child(row("Blinking cursor", blinks))
            .child(row("Thicker text", thicker))
            .child(row("Join signs such as != and =>", joined))
    }
}

/// Those of this PC in which all letters have the same width.
pub(super) fn fonts(window: &Window) -> Vec<String> {
    let text = window.text_system();
    let mut fonts = text.all_font_names();
    fonts.retain(|name| {
        if !may_be_monospace(name) {
            return false;
        }
        let id = text.resolve_font(&font(name.clone()));
        let width = |letter| text.advance(id, px(100.0), letter).map(|size| size.width);
        matches!((width('i'), width('W')), (Ok(i), Ok(w)) if (i - w).abs() < px(0.5))
    });
    fonts
}

fn stepped(value: u8, by: i16, allowed: &RangeInclusive<u8>) -> u8 {
    let (least, most) = (i16::from(*allowed.start()), i16::from(*allowed.end()));
    // Both ends come from a `u8`, so it always fits.
    u8::try_from((i16::from(value) + by).clamp(least, most)).unwrap_or(value)
}

fn row(name: &'static str, control: Div) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(38.0))
        .child(name)
        .child(control)
}

fn stepper(less: Stateful<Div>, value: u8, more: Stateful<Div>) -> Div {
    div()
        .flex()
        .items_center()
        .child(less)
        .child(div().w(px(30.0)).text_center().child(value.to_string()))
        .child(more)
}

/// Holds the choices of one setting, of which one is chosen.
pub(super) fn choices(colors: Colors) -> Div {
    div()
        .flex()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(9.0))
        .bg(colors.text.opacity(0.07))
}

pub(super) fn choice(
    name: &'static str,
    label: String,
    is_chosen: bool,
    colors: Colors,
) -> Stateful<Div> {
    div()
        // Several settings have an answer with the same name.
        .id(SharedString::from(label.clone()))
        .role(Role::RadioButton)
        .aria_label(SharedString::from(label))
        .aria_toggled(if is_chosen {
            Toggled::True
        } else {
            Toggled::False
        })
        .px(px(10.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .when(is_chosen, |choice| {
            choice
                .font_weight(FontWeight::SEMIBOLD)
                .bg(colors.accent.opacity(0.26))
        })
        .when(!is_chosen, |choice| {
            choice.hover(|style| style.bg(colors.text.opacity(0.09)))
        })
        .child(name)
}
