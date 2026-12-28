//! Messages of Windows, for a terminal that wants the user while the window is not in front.

use gpui_kit::{App, Context, Entity, Focusable, SystemNotification, Window};
use warsha_core::APP_NAME;
use warsha_core::layout::PaneId;

use super::Workbench;
use super::sidebar::{state_name, with_folder};
use crate::terminal::{Terminal, WantsUser};

/// Windows keeps the messages of a program under this name, and lets the user turn them off.
const IDENTITY: &str = "Warsha.Terminal";

/// Before the first window opens.
pub fn init(cx: &App) {
    cx.set_app_identity(IDENTITY, APP_NAME);
}

/// Other windows of this program have panes with the same numbers.
fn tag(pane: PaneId) -> String {
    format!("{}/{}", std::process::id(), pane.0)
}

impl Workbench {
    /// A click on a message goes to its terminal.
    pub(super) fn listen_to_messages(window: &Window, cx: &Context<Self>) {
        let (this, handle) = (cx.entity().downgrade(), window.window_handle());
        cx.on_system_notification_response(move |response, cx| {
            // Neither exists any more when the window has closed.
            let _ = handle.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    let mut panes = this.terminals.keys().copied();
                    let pane = panes.find(|pane| response.tag == tag(*pane));
                    window.activate_window();
                    if let Some(pane) = pane {
                        this.focus(pane, window, cx);
                    }
                })
            });
        });
    }

    pub(super) fn listen_to(
        pane: PaneId,
        terminal: &Entity<Terminal>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            terminal,
            window,
            move |this, _, _: &WantsUser, window, cx| {
                this.tell(pane, window, cx);
            },
        )
        .detach();
    }

    fn tell(&mut self, pane: PaneId, window: &Window, cx: &Context<Self>) {
        if window.is_window_active() {
            return;
        }
        let Some(terminal) = self.terminals.get(&pane) else {
            return;
        };
        let terminal = terminal.read(cx);
        // It can be over already.
        let Some(state) = state_name(terminal.state()) else {
            return;
        };
        let mut spaces = self.spaces.list().iter();
        let space = spaces.find(|space| space.layout.panes().contains(&pane));
        window.request_attention();
        self.told.insert(pane);
        cx.show_system_notification(SystemNotification {
            tag: tag(pane).into(),
            title: format!("{}: {state}", terminal.title()).into(),
            body: with_folder(
                &space.map(|space| space.title()).unwrap_or_default(),
                terminal.folder_name().as_deref(),
            )
            .into(),
            actions: Vec::new(),
        });
    }

    /// Tells each terminal whether the user looks at it, and takes back the messages that are over.
    pub(super) fn look_at_terminals(&mut self, window: &Window, cx: &mut Context<Self>) {
        let active = self.spaces.active();
        for (pane, terminal) in &self.terminals {
            let is_here = active == Some(*pane) && window.is_window_active();
            let looking = is_here && terminal.read(cx).focus_handle(cx).is_focused(window);
            terminal.update(cx, |terminal, cx| terminal.look(looking, cx));
        }
        let terminals = &self.terminals;
        self.told.retain(|pane| {
            let waits = terminals
                .get(pane)
                .is_some_and(|terminal| terminal.read(cx).state().wants_attention());
            if !waits {
                cx.dismiss_system_notification(&tag(*pane)).detach();
            }
            waits
        });
    }
}
