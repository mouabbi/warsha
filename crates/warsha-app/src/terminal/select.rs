//! Selecting text with the mouse, finding it, and copying it.

use std::time::Duration;

use gpui_kit::{
    ClipboardItem, Context, Entity, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Task, Window,
};
use warsha_term::find::Found;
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
            if !(event.modifiers.shift && engine.select_to(x, row)) {
                engine.select(by, x, row);
            }
        }
        self.selecting = Selecting {
            mouse: Some(event.position),
            scrolls: None,
        };
        cx.notify();
    }

    /// Called at each painting. The mouse can leave the terminal while it selects, so this listens
    /// to the whole window.
    pub fn follow_mouse(this: &Entity<Self>, window: &mut Window) {
        let terminal = this.downgrade();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                let _ = terminal.update(cx, |this, cx| this.mouse_moved(event, window, cx));
            }
        });
        let terminal = this.downgrade();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                let _ = terminal.update(cx, |this, _| this.selecting = Selecting::default());
            }
        });
    }

    /// Finds a text as it is written.
    pub fn find(&mut self, text: &str, cx: &mut Context<Self>) -> Found {
        cx.notify();
        self.engine().find(text)
    }

    pub fn find_next(&mut self, is_older: bool, cx: &mut Context<Self>) -> Found {
        cx.notify();
        self.engine().find_next(is_older)
    }

    pub fn end_find(&mut self, cx: &mut Context<Self>) {
        self.engine().end_find();
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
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
            self.selecting.scrolls = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(SCROLL_EVERY).await;
                    if !matches!(this.update_in(cx, Self::scroll_beside), Ok(true)) {
                        return;
                    }
                }
            }));
        }
    }

    /// The mouse can stand still, so this does not wait for it to move. Returns whether to go on:
    /// a key can bring another terminal while the button is down.
    fn scroll_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_here = self.focus.is_focused(window) && window.is_window_active();
        let Some(mouse) = self.selecting.mouse.filter(|_| is_here) else {
            self.selecting.mouse = None;
            return false;
        };
        let lines = self.lines_beside(mouse);
        self.engine().scroll(lines);
        self.select_to(mouse, cx);
        true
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
    /// program. Returns whether there was a selection, if only of empty cells.
    pub fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let text = {
            let mut engine = self.engine();
            if !engine.has_selection() {
                return false;
            }
            let text = engine.selected_text();
            engine.unselect();
            text
        };
        if let Some(text) = text {
            // As Windows programs expect it.
            let text = text.replace('\n', "\r\n");
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        // The key repeats while it is down. That must not end the program.
        self.skip_held_key();
        cx.notify();
        true
    }
}
