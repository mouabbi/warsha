//! The menus of the right mouse button.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{Context, DismissEvent, WeakEntity, Window};
use warsha_core::commands::Command;
use warsha_core::layout::PaneId;

use super::{Run, Workbench};

type Build = Box<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// An item that first goes to a terminal, and then does what the shortcut beside it does there.
fn item(
    this: &WeakEntity<Workbench>,
    pane: PaneId,
    label: &'static str,
    command: Command,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label)
        .action(Box::new(Run(command)))
        .on_click(move |event, window, cx| {
            // The window has no content any more when it closes.
            let _ = this.update(cx, |this, cx| {
                this.focus(pane, window, cx);
                let opens = matches!(
                    command,
                    Command::CloseTerminal | Command::CloseWorkspace | Command::RenameWorkspace
                );
                if opens && event.is_keyboard() {
                    // Enter is still down, and would answer what opens.
                    this.on_release = Some(command);
                } else {
                    this.run(command, window, cx);
                }
                this.skip_held_key(cx);
            });
        })
}

/// The key that closes a menu, such as Escape, can still be down. It is not for the terminal.
fn listen(this: &WeakEntity<Workbench>, cx: &mut Context<PopupMenu>) {
    let this = this.clone();
    cx.subscribe(&cx.entity(), move |_, _, _: &DismissEvent, cx| {
        let _ = this.update(cx, |this, cx| this.skip_held_key(cx));
    })
    .detach();
}

impl Workbench {
    /// The menu of a terminal, in its row and its header.
    pub(super) fn pane_menu(pane: PaneId, is_split: bool, cx: &Context<Self>) -> Build {
        let this = cx.entity().downgrade();
        Box::new(move |menu, _, cx| {
            listen(&this, cx);
            let item = |label, command| item(&this, pane, label, command);
            let mut menu = menu
                .item(item("Split right", Command::SplitRight))
                .item(item("Split below", Command::SplitBelow));
            if is_split {
                menu = menu.item(item("Fill the window, or not", Command::ZoomTerminal));
            }
            menu.item(item("Find in the output", Command::Find))
                .separator()
                .item(item("Close", Command::CloseTerminal).danger())
        })
    }

    pub(super) fn space_menu(
        number: u64,
        active: PaneId,
        is_collapsed: bool,
        cx: &Context<Self>,
    ) -> Build {
        let this = cx.entity().downgrade();
        Box::new(move |menu, _, cx| {
            listen(&this, cx);
            let collapse = if is_collapsed {
                "Show its terminals here"
            } else {
                "Hide its terminals here"
            };
            let handle = this.clone();
            menu.item(item(&this, active, "Rename", Command::RenameWorkspace))
                .item(PopupMenuItem::new(collapse).on_click(move |_, _, cx| {
                    let _ = handle.update(cx, |this, cx| this.collapse(number, cx));
                }))
                .separator()
                .item(item(&this, active, "Close workspace", Command::CloseWorkspace).danger())
        })
    }

    pub(super) fn collapse(&mut self, number: u64, cx: &mut Context<Self>) {
        self.spaces.collapse(number);
        self.skip_held_key(cx);
        cx.notify();
    }
}
