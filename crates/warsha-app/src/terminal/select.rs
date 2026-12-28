//! Selecting text with the mouse, and copying it.

use std::time::Duration;

use gpui_kit::{
    ClipboardItem, Context, Entity, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Task, Window,
};
use warsha_term::select::By;

use super::Terminal;

/// While the mouse is above or below the text, it scrolls this often.
const SCROLL_EVERY: Duration = Duration::from_millis(50);

/// What the mouse does while its button is down.
#[derive(Default)]
pub struct Selecting {
    /// Where the mouse is. `None` when it does not select.
    mouse: Option<Point<Pixels>>,
    scrolls: Option<Task<()>>,
}

impl Terminal {
    /// One click selects letters, two words and three lines. Alt selects a block, and Shift goes
    /// on with the selection that is there.
    pub fn begin_selecting(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let by = match event.click_count.saturating_sub(1) % 3 {
            0 if event.modifiers.alt => By::Block,
            0 => By::Letter,
            1 => By::Word,
            _ => By::Line,
        };
        let (x, row) = self.grid.place_at(event.position);
        {
            let mut engine = self.engine();
            if event.modifiers.shift && engine.has_selection() {
                engine.select_to(x, row);
            } else {
                engine.select(by, x, row);
            }
        }
        self.selecting.mouse = Some(event.position);
        cx.notify();
    }

    /// Called at each painting. The mouse can leave the terminal while it selects, so this listens
    /// to the whole window.
    pub fn follow_mouse(this: &Entity<Self>, window: &mut Window) {
        let terminal = this.downgrade();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.capture() {
                let _ = terminal.update(cx, |this, cx| this.mouse_moved(event, cx));
            }
        });
        let terminal = this.downgrade();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                let _ = terminal.update(cx, |this, _| this.selecting = Selecting::default());
            }
        });
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.selecting.mouse.is_none() {
            return;
        }
        // The button went up where the window did not see it.
        if !event.dragging() {
            self.selecting = Selecting::default();
            return;
        }
        self.selecting.mouse = Some(event.position);
        self.select_to(event.position, cx);
        if self.lines_beside(event.position) == 0 {
            self.selecting.scrolls = None;
        } else if self.selecting.scrolls.is_none() {
            self.selecting.scrolls = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(SCROLL_EVERY).await;
                    if this.update(cx, Self::scroll_beside).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// The mouse can stand still, so this does not wait for it to move.
    fn scroll_beside(&mut self, cx: &mut Context<Self>) {
        if let Some(mouse) = self.selecting.mouse {
            let lines = self.lines_beside(mouse);
            self.engine().scroll(lines);
            self.select_to(mouse, cx);
        }
    }

    fn lines_beside(&self, mouse: Point<Pixels>) -> i32 {
        let rows = self.engine().size().rows;
        self.grid.lines_beside(mouse, rows)
    }

    fn select_to(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, row) = self.grid.place_at(mouse);
        self.engine().select_to(x, row);
        cx.notify();
    }

    /// Copies the selected text and ends the selection, so that the next Ctrl+C goes to the
    /// program. Returns whether there was any.
    pub fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.engine().selected_text() else {
            return false;
        };
        // As Windows programs expect it.
        let text = text.replace('\n', "\r\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.engine().unselect();
        // The key repeats while it is down. That must not end the program.
        self.skip_held_key();
        cx.notify();
        true
    }
}
