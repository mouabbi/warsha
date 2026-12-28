//! The bar that finds text in the output of one terminal.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, Focusable, Role, Stateful, Subscription, Window, div, px};
use warsha_core::layout::PaneId;
use warsha_term::find::{Found, MOST};

use super::{CloseFind, FindNewer, FindOlder, Workbench};
use crate::terminal::Terminal;
use crate::ui::{Colors, icon, icon_button};

pub const CONTEXT: &str = "Find";

pub struct Find {
    pub pane: PaneId,
    input: Entity<InputState>,
    found: Found,
    _typed: Subscription,
}

impl Find {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }
}

impl Workbench {
    /// Opens the bar in the active terminal, or goes back to its text field.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.spaces.active() else {
            return;
        };
        if let Some(find) = self.find.as_ref().filter(|find| find.pane == pane) {
            find.input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        self.end_find(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in the output"));
        let typed = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value();
                this.search(cx, |terminal, cx| terminal.find(&text, cx));
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.find = Some(Find {
            pane,
            input,
            found: Found::default(),
            _typed: typed,
        });
        cx.notify();
    }

    fn search(
        &mut self,
        cx: &mut Context<Self>,
        search: impl FnOnce(&mut Terminal, &mut Context<Terminal>) -> Found,
    ) {
        if let Some(find) = &mut self.find
            && let Some(terminal) = self.terminals.get(&find.pane)
        {
            find.found = terminal.update(cx, search);
            cx.notify();
        }
    }

    fn step_find(&mut self, is_older: bool, cx: &mut Context<Self>) {
        self.search(cx, |terminal, cx| terminal.find_next(is_older, cx));
    }

    fn end_find(&mut self, cx: &mut Context<Self>) {
        if let Some(find) = self.find.take()
            && let Some(terminal) = self.terminals.get(&find.pane)
        {
            terminal.update(cx, |terminal, cx| terminal.end_find(cx));
        }
    }

    /// The place that was chosen stays selected, so that it can be copied.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.find.as_ref().map(|find| find.pane);
        self.end_find(cx);
        if let Some(pane) = pane {
            self.focus(pane, window, cx);
        }
        self.skip_held_key(cx);
        cx.notify();
    }

    /// Lies over the upper right corner of its terminal.
    pub(super) fn draw_find(
        &self,
        pane: PaneId,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let find = self.find.as_ref().filter(|find| find.pane == pane)?;
        // A terminal can be dropped here.
        if cx.has_active_drag() {
            return None;
        }
        let Found { place, count } = find.found;
        let result = match count {
            0 if find.input.read(cx).value().is_empty() => String::new(),
            0 => "None".to_owned(),
            MOST => format!("{place} of {MOST}+"),
            _ => format!("{place} of {count}"),
        };
        let button = |id, name, label| icon_button(id, name, 24.0, label, colors);
        let bar = div()
            .id("find")
            .key_context(CONTEXT)
            .role(Role::Search)
            .aria_label("Find in the output")
            .on_action(cx.listener(|this, _: &FindOlder, _, cx| this.step_find(true, cx)))
            .on_action(cx.listener(|this, _: &FindNewer, _, cx| this.step_find(false, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, window, cx| this.close_find(window, cx)))
            .absolute()
            .top(px(6.0))
            .right(px(6.0))
            .w(px(330.0))
            .max_w_full()
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.0))
            .h(px(36.0))
            .pl(px(10.0))
            .pr(px(6.0))
            .rounded(px(11.0))
            .border_1()
            .border_color(colors.text.opacity(0.16))
            .bg(colors.surface)
            .shadow_md()
            .child(icon("search", 14.0, colors.muted))
            .child(
                Input::new(&find.input)
                    .aria_label("Find in the output")
                    .appearance(false)
                    .flex_1(),
            )
            .child(
                LiveRegion::new("find result", result)
                    .flex_none()
                    .px(px(4.0))
                    .text_size(px(11.0))
                    .text_color(colors.muted),
            )
            .child(
                button("find older", "chevron-up", "Further up (Enter)")
                    .on_click(cx.listener(|this, _, _, cx| this.step_find(true, cx))),
            )
            .child(
                button("find newer", "chevron-down", "Further down (Shift+Enter)")
                    .on_click(cx.listener(|this, _, _, cx| this.step_find(false, cx))),
            )
            .child(
                button("close find", "x", "Close (Escape)")
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            );
        Some(bar)
    }
}
