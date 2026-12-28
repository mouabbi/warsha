//! Giving a workspace a name, in its row of the sidebar.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, Focusable, Subscription, Window, div};

use super::{CancelName, TakeName, Workbench};

pub const CONTEXT: &str = "Name";

pub struct Naming {
    pub workspace: u64,
    input: Entity<InputState>,
    _left: Subscription,
}

impl Workbench {
    pub(super) fn begin_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_naming(true, window, cx);
        let Some(space) = self.spaces.shown() else {
            return;
        };
        let workspace = space.number;
        let name = space.title();
        self.has_sidebar = true;
        self.is_focus_mode = false;
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name)
                .placeholder(format!("Workspace {workspace}"))
        });
        let left = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            // Another place or another window took the focus.
            if matches!(event, InputEvent::Blur) {
                this.end_naming(true, window, cx);
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            // Typing replaces the name.
            input.select_all(window, cx);
        });
        self.naming = Some(Naming {
            workspace,
            input,
            _left: left,
        });
        cx.notify();
    }

    fn end_naming(&mut self, takes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.take() else {
            return;
        };
        if takes {
            let name = naming.input.read(cx).value();
            self.spaces.rename(naming.workspace, &name);
        }
        // When another place took the focus, it stays there.
        if naming.input.read(cx).focus_handle(cx).is_focused(window) {
            self.back_to_terminal(window, cx);
        }
        cx.notify();
    }

    /// The text field, in place of the name.
    pub(super) fn draw_naming(&self, workspace: u64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let naming = self.naming.as_ref()?;
        let field: Div = div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &TakeName, window, cx| {
                this.end_naming(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelName, window, cx| {
                this.end_naming(false, window, cx);
            }))
            // Most places in the window do not take the focus.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.end_naming(true, window, cx);
            }))
            .flex_1()
            .min_w_0()
            .child(
                Input::new(&naming.input)
                    .aria_label("Name of the workspace")
                    .appearance(false),
            );
        (naming.workspace == workspace).then(|| field.into_any_element())
    }
}
