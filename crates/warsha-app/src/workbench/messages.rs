//! Messages of Windows, for a terminal that wants the user while the window is not in front.

use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Entity, Focusable, SystemNotification, Window};
use warsha_core::APP_NAME;
use warsha_core::activity::State;
use warsha_core::layout::PaneId;

use super::Workbench;
use crate::terminal::{StateChanged, Terminal};

/// Windows keeps the messages of a program under this name, and lets the user turn them off.
const IDENTITY: &str = "Warsha.Terminal";

/// Between two messages of the same terminal, so that no program can flood the screen.
const PAUSE: Duration = Duration::from_secs(5);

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
            move |this, _, _: &StateChanged, window, cx| {
                this.tell(pane, window, cx);
            },
        )
        .detach();
    }

    fn tell(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminals.get(&pane) else {
            return;
        };
        let state = terminal.read(cx).state();
        if !state.wants_attention() {
            if self.told.remove(&pane) {
                cx.dismiss_system_notification(&tag(pane)).detach();
            }
            return;
        }
        // The question before closing is a window of its own, but the user is here.
        if window.is_window_active() || self.is_asking {
            return;
        }
        let last = self.last_message.get(&pane);
        if let Some(rest) = last.and_then(|at| PAUSE.checked_sub(at.elapsed())) {
            // What is true at the end of the pause counts.
            if self.told_later.insert(pane) {
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(rest).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.told_later.remove(&pane);
                        this.tell(pane, window, cx);
                    });
                })
                .detach();
            }
            return;
        }
        self.last_message.insert(pane, Instant::now());
        self.told.insert(pane);
        window.request_attention();
        cx.show_system_notification(SystemNotification {
            tag: tag(pane).into(),
            title: match state {
                State::Done => "A program is done",
                State::Error => "A program failed",
                _ => "A program needs you",
            }
            .into(),
            body: self.place(pane).into(),
            actions: Vec::new(),
        });
    }

    /// Only words of Warsha and of the user. A program can choose its title and its folder.
    fn place(&self, pane: PaneId) -> String {
        let places = self.spaces.list().iter().find_map(|space| {
            let panes = space.layout.panes();
            let place = panes.iter().position(|other| *other == pane)?;
            Some(if panes.len() > 1 {
                format!("{}, terminal {}", space.title(), place + 1)
            } else {
                space.title()
            })
        });
        places.unwrap_or_default()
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
        self.last_message
            .retain(|pane, _| terminals.contains_key(pane));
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
