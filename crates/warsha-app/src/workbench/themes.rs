//! The settings: the theme, and how text looks. Each choice is seen at once.

use std::ops::Range;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, Entity, Focusable, FontWeight, Hsla, MouseButton, Role, ScrollStrategy,
    SharedString, Stateful, Subscription, UniformListScrollHandle, Window, black, div, px, rgb,
    uniform_list, white,
};
use warsha_core::theme::{self, Kind, Rgb, Theme};

use super::text::{choice, choices};
use super::{
    CloseThemes, MARGIN, NextTheme, PreviousTheme, TakeTheme, ThemeAbove, ThemeBelow, Workbench,
};
use crate::config::Config;
use crate::ui::{self, Colors, TERMINAL_FONT, floating, icon, icon_button};

pub const CONTEXT: &str = "Themes";
/// Cards beside each other.
const COLUMNS: usize = 3;
/// Of the list of themes.
const HEIGHT: f32 = 318.0;
const KINDS: [(Kind, &str); 3] = [
    (Kind::All, "All"),
    (Kind::Light, "Light"),
    (Kind::Dark, "Dark"),
];

/// The open panel.
pub struct Gallery {
    input: Entity<InputState>,
    kind: Kind,
    /// The themes that fit the typed text and the kind.
    found: Vec<&'static Theme>,
    scroll: UniformListScrollHandle,
    /// Those of this PC whose letters all have the same width.
    pub fonts: Vec<String>,
    _typed: Subscription,
}

impl Gallery {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn place(&self, theme: &Theme) -> Option<usize> {
        self.found.iter().position(|found| found.id == theme.id)
    }

    fn search(&mut self, cx: &Context<Workbench>) {
        self.found = theme::find(&self.input.read(cx).value(), self.kind);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }
}

impl Workbench {
    pub(super) fn toggle_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.is_some() {
            return self.close_themes(&CloseThemes, window, cx);
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search themes"));
        let typed = cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(gallery) = &mut this.gallery
            {
                gallery.search(cx);
                cx.notify();
            }
        });
        // Keys choose a theme now, and do not go to the program.
        input.update(cx, |input, cx| input.focus(window, cx));
        let gallery = Gallery {
            input,
            kind: Kind::All,
            found: theme::find("", Kind::All),
            scroll: UniformListScrollHandle::new(),
            fonts: super::text::fonts(window),
            _typed: typed,
        };
        if let Some(place) = gallery.place(Config::theme(cx)) {
            let row = place / COLUMNS;
            gallery.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.gallery = Some(gallery);
        cx.notify();
    }

    fn close_themes(&mut self, _: &CloseThemes, window: &mut Window, cx: &mut Context<Self>) {
        self.gallery = None;
        self.back_to_terminal(window, cx);
    }

    /// After a search, Enter takes the first theme, unless one of them is chosen already.
    fn take_theme(&mut self, _: &TakeTheme, window: &mut Window, cx: &mut Context<Self>) {
        let now = Config::theme(cx);
        let gallery = self.gallery.as_ref();
        let first = gallery
            .filter(|gallery| !gallery.input.read(cx).value().is_empty())
            .filter(|gallery| gallery.place(now).is_none())
            .and_then(|gallery| gallery.found.first().copied());
        if let Some(theme) = first {
            self.choose_theme(theme, cx);
        }
        self.close_themes(&CloseThemes, window, cx);
    }

    fn step_theme(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(gallery) = &self.gallery else {
            return;
        };
        let count = gallery.found.len() as isize;
        // After a search, the theme of now may not be there.
        let next = match gallery.place(Config::theme(cx)) {
            Some(place) if by.abs() == 1 => (place as isize + by).rem_euclid(count),
            Some(place) => {
                let next = place as isize + by;
                if next < 0 || next >= count {
                    return;
                }
                next
            }
            None => 0,
        };
        let Some(theme) = gallery.found.get(next as usize).copied() else {
            return;
        };
        let row = next as usize / COLUMNS;
        gallery.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        self.choose_theme(theme, cx);
    }

    fn show_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Some(gallery) = &mut self.gallery {
            gallery.kind = kind;
            gallery.search(cx);
            cx.notify();
        }
    }

    /// Only the rows that can be seen.
    fn theme_rows(&self, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(gallery) = &self.gallery else {
            return Vec::new();
        };
        let colors = Colors::get(cx);
        let chosen = Config::theme(cx).id;
        let mut drawn = Vec::new();
        for row in rows {
            let themes = gallery.found.iter().skip(row * COLUMNS).take(COLUMNS);
            let cards = themes.copied().map(|theme| {
                card(theme, theme.id == chosen, colors)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_theme(theme, cx)))
            });
            let cards: Vec<_> = cards.collect();
            drawn.push(
                div()
                    // The list gives a grid no width, and the cards would follow their names.
                    .w_full()
                    .grid()
                    .grid_cols(COLUMNS as u16)
                    .gap(px(10.0))
                    .pb(px(10.0))
                    .children(cards),
            );
        }
        drawn
    }

    pub(super) fn choose_theme(&mut self, theme: &'static Theme, cx: &mut Context<Self>) {
        Config::set_theme(theme, cx);
        ui::apply(theme, cx);
        for terminal in self.terminals.values() {
            terminal.update(cx, |terminal, cx| terminal.set_theme(theme, cx));
        }
        cx.notify();
    }

    /// Lies over everything below the top bar, so that a click beside the panel closes it.
    pub(super) fn themes(
        &self,
        gallery: &Gallery,
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let kinds = KINDS.map(|(kind, name)| {
            let label = format!("Themes: {name}");
            choice(name, label, kind == gallery.kind, colors)
                .on_click(cx.listener(move |this, _, _, cx| this.show_kind(kind, cx)))
        });
        let count = match gallery.found.len() {
            0 => "Nothing found".to_owned(),
            1 => "1 theme".to_owned(),
            count => format!("{count} themes"),
        };
        let name = Config::theme(cx).name;
        let rows = gallery.found.len().div_ceil(COLUMNS);
        let room = window.viewport_size().height - px(self.top() + MARGIN);
        let list = uniform_list(
            "themes",
            rows,
            cx.processor(|this, rows: Range<usize>, _, cx| this.theme_rows(rows, cx)),
        )
        .track_scroll(&gallery.scroll)
        .size_full();
        let list = div()
            .id("theme list")
            .role(Role::ListBox)
            .aria_label("Themes")
            .flex_none()
            .h(px(HEIGHT).min(room * 0.5))
            // In a low window the panel scrolls too, but not together with the list.
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(list);
        let panel = floating("theme panel", colors)
            .key_context(CONTEXT)
            .role(Role::Dialog)
            .aria_label(format!("Settings, theme: {name}"))
            .on_action(cx.listener(Self::close_themes))
            .on_action(cx.listener(Self::take_theme))
            .on_action(cx.listener(|this, _: &NextTheme, _, cx| this.step_theme(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousTheme, _, cx| this.step_theme(-1, cx)))
            .on_action(
                cx.listener(|this, _: &ThemeAbove, _, cx| this.step_theme(-(COLUMNS as isize), cx)),
            )
            .on_action(
                cx.listener(|this, _: &ThemeBelow, _, cx| this.step_theme(COLUMNS as isize, cx)),
            )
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
                            .child("Settings"),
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
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .pl(px(10.0))
                            .rounded(px(9.0))
                            .bg(colors.text.opacity(0.07))
                            .child(icon("search", 14.0, colors.muted))
                            .child(
                                Input::new(&gallery.input)
                                    .aria_label("Search themes")
                                    .appearance(false)
                                    .flex_1(),
                            ),
                    )
                    .child(choices(colors).children(kinds)),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .text_size(px(12.0))
                    .text_color(colors.muted)
                    .child(count.clone())
                    .child(name),
            )
            // The focus stays in the text field, so a screen reader would not tell the theme.
            .child(
                LiveRegion::new("theme choice", format!("{name}, {count}"))
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
            .child(Self::text_settings(colors, cx));
        // The top bar stays free, to move and close the window.
        div()
            .absolute()
            .top(px(self.top()))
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
        .min_w_0()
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
                .truncate()
                .when(is_chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                .child(theme.name),
        )
}
