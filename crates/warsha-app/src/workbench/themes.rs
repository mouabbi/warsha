//! The panel to choose a theme. Each choice is seen at once.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, BoxShadow, Context, Div, FontWeight, Hsla, MouseButton, Role, SharedString,
    Stateful, Window, black, div, px, rgb, white,
};
use warsha_core::theme::{PRESETS, Rgb, Theme};

use super::{CloseThemes, MARGIN, NextTheme, OpenThemes, PreviousTheme, TOP_BAR, Workbench};
use crate::config::Config;
use crate::ui::{self, Colors, TERMINAL_FONT, icon_button};

pub const CONTEXT: &str = "Themes";

impl Workbench {
    pub(super) fn toggle_themes(
        &mut self,
        _: &OpenThemes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_themes {
            return self.close_themes(&CloseThemes, window, cx);
        }
        self.has_themes = true;
        // Keys choose a theme now, and do not go to the program.
        window.focus(&self.themes_focus, cx);
        cx.notify();
    }

    fn close_themes(&mut self, _: &CloseThemes, window: &mut Window, cx: &mut Context<Self>) {
        self.has_themes = false;
        if let Some(pane) = self.spaces.active() {
            self.focus(pane, window, cx);
        }
        cx.notify();
    }

    fn step_theme(&mut self, by: isize, cx: &mut Context<Self>) {
        let now = Config::theme(cx).id;
        let at = PRESETS.iter().position(|theme| theme.id == now);
        let count = PRESETS.len() as isize;
        let next = (at.unwrap_or(0) as isize + by).rem_euclid(count);
        self.choose_theme(&PRESETS[next as usize], cx);
    }

    fn choose_theme(&mut self, theme: &'static Theme, cx: &mut Context<Self>) {
        Config::set_theme(theme, cx);
        ui::apply(theme, cx);
        for terminal in self.terminals.values() {
            terminal.update(cx, |terminal, cx| terminal.set_theme(theme, cx));
        }
        cx.notify();
    }

    /// Lies over everything below the top bar, so that a click beside the panel closes it.
    pub(super) fn themes(&self, window: &Window, colors: Colors, cx: &mut Context<Self>) -> Div {
        let chosen = Config::theme(cx).id;
        let cards = PRESETS.iter().map(|theme| {
            card(theme, theme.id == chosen, colors)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_theme(theme, cx)))
                .into_any_element()
        });
        let cards: Vec<AnyElement> = cards.collect();
        let room = window.viewport_size().height - px(TOP_BAR + MARGIN);
        let panel = floating("theme panel", colors)
            .key_context(CONTEXT)
            .track_focus(&self.themes_focus)
            .role(Role::Dialog)
            .aria_label(format!("Theme: {}", Config::theme(cx).name))
            .on_action(cx.listener(Self::close_themes))
            .on_action(cx.listener(|this, _: &NextTheme, _, cx| this.step_theme(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousTheme, _, cx| this.step_theme(-1, cx)))
            .top_0()
            .right(px(MARGIN))
            .max_h(room)
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Theme"),
                    )
                    .child(
                        icon_button("close themes", "x", 24.0, "Close (Escape)", colors).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.close_themes(&CloseThemes, window, cx);
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .grid()
                    .grid_cols(3)
                    .gap(px(10.0))
                    .children(cards),
            );
        // The top bar stays free, to move and close the window.
        div()
            .absolute()
            .top(px(TOP_BAR))
            .bottom_0()
            .left_0()
            .right_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_themes(&CloseThemes, window, cx)),
            )
            .child(panel.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
    }

    /// What went wrong with the settings file, until the user closes it.
    pub(super) fn notice(colors: Colors, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let problem = Config::problem(cx)?;
        let close = icon_button("close notice", "x", 24.0, "Close", colors).on_click(cx.listener(
            |_, _, _, cx| {
                Config::forget_problem(cx);
                cx.notify();
            },
        ));
        let notice = floating("notice", colors)
            .role(Role::Alert)
            .aria_label(SharedString::from(problem.clone()))
            .bottom(px(2.0 * MARGIN))
            .right(px(2.0 * MARGIN))
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .text_size(px(12.0))
                    .child(div().flex_1().min_w_0().child(problem))
                    .child(close),
            );
        Some(notice)
    }
}

/// A panel over the window (SPEC.md, section 5.2).
fn floating(id: &'static str, colors: Colors) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .w(px(420.0))
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(colors.text.opacity(0.16))
        .bg(colors.surface)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(12.0), black().opacity(0.28)).blur_radius(px(24.0)),
        ])
}

/// A small terminal in the colours of a theme, above its name.
fn card(theme: &'static Theme, is_chosen: bool, colors: Colors) -> Stateful<Div> {
    let color = |color: Rgb| -> Hsla { rgb(color.value()).into() };
    let word = |text: &'static str, tint: Rgb| div().text_color(color(tint)).child(text);
    let dots = [1, 3, 2, 4, 5, 6].map(|at| {
        div()
            .size(px(7.0))
            .rounded_full()
            .bg(color(theme.palette[at]))
    });
    let rim = if theme.dark { white() } else { black() };
    let preview = div()
        .h(px(66.0))
        .flex()
        .flex_col()
        .justify_between()
        .p(px(8.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(rim.opacity(0.12))
        .bg(color(theme.background))
        .font_family(TERMINAL_FONT)
        .text_size(px(10.0))
        .child(
            div()
                .flex()
                .gap(px(5.0))
                .child(word("~", theme.palette[4]))
                .child(word("claude", theme.foreground)),
        )
        .child(word("✓ done", theme.palette[2]))
        .child(div().flex().gap(px(4.0)).children(dots));
    div()
        .id(theme.id)
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(theme.name))
        .aria_selected(is_chosen)
        .p(px(4.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .when(is_chosen, |card| {
            card.border_color(colors.accent)
                .bg(colors.accent.opacity(0.16))
        })
        .when(!is_chosen, |card| {
            card.hover(|style| style.bg(colors.text.opacity(0.07)))
        })
        .child(preview)
        .child(
            div()
                .pt(px(5.0))
                .pb(px(1.0))
                .px(px(5.0))
                .text_size(px(11.5))
                .when(is_chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                .child(theme.name),
        )
}
