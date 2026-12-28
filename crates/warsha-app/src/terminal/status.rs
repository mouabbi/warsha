//! What the program in a terminal is doing, from what it says about itself. The rules are in
//! `warsha_core::activity`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::{Context, EventEmitter};
use warsha_core::activity::{Activity, Signal, State};
use warsha_term::engine::Happened;
use warsha_term::status::{self, Progress, PromptMark, StatusEvent};

use super::{Terminal, lock};

const TICK: Duration = Duration::from_secs(1);

/// The program waits for the user, finished its work, or failed.
pub struct WantsUser;

impl EventEmitter<WantsUser> for Terminal {}

/// Returns whether the state changed.
pub fn keep_state(activity: &Mutex<Activity>, happened: &[Happened]) -> bool {
    let mut activity = lock(activity);
    let before = activity.state();
    let now = Instant::now();
    // The engine gives titles after the rest of the same output. A last title that comes together
    // with the next prompt must not look like new work.
    let is_title = |happened: &&Happened| matches!(happened, Happened::Title(_));
    let titles = happened.iter().filter(is_title);
    let others = happened.iter().filter(|happened| !is_title(happened));
    for signal in titles.chain(others).filter_map(signal) {
        activity.signal(signal, now);
    }
    activity.state() != before
}

/// The program of the terminal itself ended.
pub fn end(activity: &Mutex<Activity>) {
    lock(activity).signal(Signal::CommandEnd, Instant::now());
}

fn signal(happened: &Happened) -> Option<Signal<'_>> {
    let event = match happened {
        Happened::Status(event) => event,
        Happened::Title(title) => return Some(Signal::Title(title.as_deref().unwrap_or_default())),
        Happened::Bell => return Some(Signal::Bell),
        Happened::Reply(_) => return None,
    };
    Some(match event {
        StatusEvent::Progress(Progress::Remove) => Signal::ProgressEnd,
        StatusEvent::Progress(Progress::Error(_)) => Signal::ProgressError,
        StatusEvent::Progress(Progress::Set(_) | Progress::Indeterminate | Progress::Paused(_)) => {
            Signal::Progress
        }
        StatusEvent::Notification { .. } => Signal::Notification,
        StatusEvent::Prompt(PromptMark::OutputStart) => Signal::CommandStart,
        StatusEvent::Prompt(PromptMark::PromptStart | PromptMark::CommandEnd { .. }) => {
            Signal::CommandEnd
        }
        StatusEvent::Program(report) => {
            let id = report.id.as_deref();
            let state = match report.state {
                status::State::Idle => State::Idle,
                status::State::Working { .. } => State::Working,
                status::State::Done => State::Done,
                status::State::Blocked { .. } => State::NeedsInput,
                status::State::Error => State::Error,
                status::State::Clear => return Some(Signal::Clear { id }),
            };
            Signal::Report { id, state }
        }
        StatusEvent::Reset => Signal::Reset,
        StatusEvent::Folder(_)
        | StatusEvent::SupportQuery
        | StatusEvent::Prompt(PromptMark::InputStart) => return None,
    })
}

impl Terminal {
    pub fn state(&self) -> State {
        lock(&self.activity).state()
    }

    /// Since when the user should look at this terminal, if they should.
    pub fn waits_since(&self) -> Option<Instant> {
        let activity = lock(&self.activity);
        let waits = activity.state().wants_attention();
        activity.changed().filter(|_| waits)
    }

    /// The user knows about it without going there.
    pub fn mark_as_seen(&mut self, cx: &mut Context<Self>) {
        self.look(true, cx);
        self.look(false, cx);
    }

    /// Called before each picture. What the user looks at needs no mark.
    pub fn look(&mut self, looking: bool, cx: &mut Context<Self>) {
        lock(&self.activity).look(looking, Instant::now());
        // The picture shows this one, so the same state again later is news.
        self.note_state(cx);
    }

    /// Returns whether the state is another one than the last time.
    pub(super) fn note_state(&mut self, cx: &mut Context<Self>) -> bool {
        let state = self.state();
        let is_new = std::mem::replace(&mut self.known_state, state) != state;
        if is_new && state.wants_attention() {
            cx.emit(WantsUser);
        }
        is_new
    }

    /// Work can end without a word. This looks after it each second, and only while there is some.
    pub(super) fn watch_work(&mut self, cx: &mut Context<Self>) {
        if self.ticks.is_some() || !lock(&self.activity).needs_tick() {
            return;
        }
        self.ticks = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes_on = this.update(cx, |this, cx| {
                    let goes_on = {
                        let mut activity = lock(&this.activity);
                        activity.tick(Instant::now());
                        activity.needs_tick()
                    };
                    if !goes_on {
                        this.ticks = None;
                    }
                    // A picture without a change would only cost power.
                    if this.note_state(cx) {
                        cx.notify();
                    }
                    goes_on
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
    }
}
