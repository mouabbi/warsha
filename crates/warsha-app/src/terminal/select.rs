//! The mouse for programs, and selecting text with it, finding it, and copying it.

use std::time::Duration;

use gpui_kit::{
    ClipboardItem, Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Task, Window,
};
use warsha_term::find::Found;
use warsha_term::keys::{self, Button, Mods, Mouse};
use warsha_term::select::By;

use super::{Terminal, to_mods};

/// While the mouse is above or below the text, it scrolls this often.
const SCROLL_EVERY: Duration = Duration::from_millis(50);

/// What the mouse does while its button is down.
#[derive(Default)]
pub struct Selecting {
    /// Where the mouse is. `None` when it does not select.
    mouse: Option<Point<Pixels>>,
    scrolls: Option<Task<()>>,
}

/// The mouse, while a program gets it.
#[derive(Default)]
pub struct Reporting {
    button: Option<Button>,
    /// The cell that the program knows.
    cell: Option<(u16, u16)>,
}

fn button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

impl Terminal {
    /// The program gets a click when it asked for the mouse. Otherwise the left button selects.
    /// A link that is shown as one comes before both.
    pub fn mouse_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.point_at(Some(event.position), event.modifiers, cx);
        if event.button == MouseButton::Left && event.click_count == 1 && self.open_link(cx) {
            return;
        }
        // One button at a time.
        if self.selecting.mouse.is_some() && event.button != MouseButton::Left {
            return;
        }
        if self.engine().wants_mouse(to_mods(event.modifiers)) {
            let pressed = button(event.button);
            // The same one again: it went up while another workspace was shown.
            let before = self.reporting.button;
            if let Some(button) = pressed.filter(|_| before.is_none() || before == pressed) {
                self.engine().unselect();
                self.reporting.button = pressed;
                self.report(Mouse::Down(button), event.position, event.modifiers);
                cx.notify();
            }
        } else if event.button == MouseButton::Left {
            self.begin_selecting(event, cx);
        }
    }

    /// The mouse over this terminal, without a button.
    pub fn hover(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let place = event.pressed_button.is_none().then_some(event.position);
        self.point_at(place, event.modifiers, cx);
        if event.pressed_button.is_none() && self.reporting.button.is_none() {
            let wants_mouse = self.engine().wants_mouse(to_mods(event.modifiers));
            if wants_mouse {
                self.report(Mouse::Move(None), event.position, event.modifiers);
            }
        }
    }

    fn report(&mut self, what: Mouse, position: Point<Pixels>, modifiers: Modifiers) {
        let (mode, size) = {
            let engine = self.engine();
            (engine.mode(), engine.size())
        };
        // The mouse can be beside the cells while a button is down.
        let (col, row) = self.grid.cell_at(position);
        let cell = (col.min(size.cols - 1), row.min(size.rows - 1));
        let is_same = self.reporting.cell.replace(cell) == Some(cell);
        if is_same && matches!(what, Mouse::Move(_)) {
            return;
        }
        if let Some(bytes) = keys::mouse(what, cell.0, cell.1, to_mods(modifiers), mode) {
            self.send(bytes);
        }
    }

    /// One click selects letters, two words and three lines. Alt selects a block, and Shift goes
    /// on with the selection that is there.
    fn begin_selecting(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let by = match event.click_count.saturating_sub(1) % 3 {
            0 if event.modifiers.alt => By::Block,
            0 => By::Letter,
            1 => By::Word,
            _ => By::Line,
        };
        let (x, row) = self.grid.place_at(event.position);
        {
            let mut engine = self.engine();
            // For a program with the mouse, Shift only says that the user selects.
            let goes_on = event.modifiers.shift
                && event.click_count == 1
                && !engine.wants_mouse(Mods::default());
            if !(goes_on && engine.select_to(x, row)) {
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
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                let _ = terminal.update(cx, |this, _| this.mouse_up(event));
            }
        });
    }

    fn mouse_up(&mut self, event: &MouseUpEvent) {
        self.selecting = Selecting::default();
        if let Some(button) = self
            .reporting
            .button
            .take_if(|pressed| button(event.button) == Some(*pressed))
        {
            self.report(Mouse::Up(button), event.position, event.modifiers);
        }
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
        if !self.grid.bounds().contains(&event.position) {
            self.point_at(None, event.modifiers, cx);
        }
        if let Some(pressed) = self.reporting.button {
            if event.pressed_button.is_some() {
                self.report(Mouse::Move(Some(pressed)), event.position, event.modifiers);
            } else {
                // It went up where the window did not see it.
                self.reporting.button = None;
                self.report(Mouse::Up(pressed), event.position, event.modifiers);
            }
        }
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
