//! The cursor that blinks, when the settings say so.

use std::time::Duration;

use gpui_kit::{Context, Task};

use super::Terminal;

/// Windows uses the same one.
const PHASE: Duration = Duration::from_millis(530);
/// About ten seconds. Then the cursor stays, so that a terminal that waits costs nothing.
const PHASES: u8 = 20;

#[derive(Default)]
pub struct Blinking {
    /// The column and the row.
    place: (u16, u16),
    /// How many have passed since the cursor moved. It is away in every second one.
    phases: u8,
    next: Option<Task<()>>,
}

impl Terminal {
    /// Whether to draw the cursor now. Each move shows it, and begins anew.
    pub(super) fn blink(&mut self, place: (u16, u16), cx: &mut Context<Self>) -> bool {
        let blinking = &mut self.blinking;
        if blinking.place != place {
            *blinking = Blinking {
                place,
                ..Blinking::default()
            };
        }
        if blinking.next.is_none() && blinking.phases < PHASES {
            blinking.next = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PHASE).await;
                let _ = this.update(cx, |this, cx| {
                    this.blinking.next = None;
                    this.blinking.phases += 1;
                    cx.notify();
                });
            }));
        }
        blinking.phases.is_multiple_of(2)
    }

    pub(super) fn stop_blinking(&mut self) {
        self.blinking = Blinking::default();
    }
}
