//! What a pane is doing: the timing rules of Govi's `GoviActivity.swift`, and which source counts
//! when several speak (SPEC.md, section 6.4). Screen text is never used.
//!
//! A program that reports its own state (OSC 7501, also through hc) is believed, and nothing else
//! counts until it ends. For other programs the state is inferred from progress, titles,
//! notifications and the bell.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Work shorter than this gives no "Done".
const SHORT_WORK: Duration = Duration::from_secs(3);
/// This many title changes within the window count as work.
const TITLE_CHANGES: usize = 3;
const TITLE_WINDOW: Duration = Duration::from_secs(4);
/// How long progress counts when no program is known to run.
const PROGRESS_LIFE: Duration = Duration::from_secs(15);
/// The limit of the protocol for records of one terminal.
const MAX_RECORDS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Working,
    NeedsInput,
    Done,
    Error,
}

impl State {
    /// States that the user has to see. They count for the badge.
    pub fn wants_attention(self) -> bool {
        matches!(self, Self::NeedsInput | Self::Done | Self::Error)
    }

    /// The state that one mark for several terminals shows: a question first, as work stands still
    /// until the user answers.
    pub fn most_urgent(states: impl Iterator<Item = Self>) -> Self {
        let order = [
            Self::Idle,
            Self::Working,
            Self::Done,
            Self::Error,
            Self::NeedsInput,
        ];
        let states = states.max_by_key(|state| order.iter().position(|other| other == state));
        states.unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal<'a> {
    /// A program reports the state of one of its records; `None` is the root. For a state that
    /// comes from hc, use the root.
    Report {
        id: Option<&'a str>,
        state: State,
    },
    /// A program removes a record and all below it.
    Clear {
        id: Option<&'a str>,
    },
    /// Progress is shown, also when paused.
    Progress,
    ProgressError,
    ProgressEnd,
    /// The program sent a message for the user.
    Notification,
    Bell,
    Title(&'a str),
    /// The shell started a command.
    CommandStart,
    /// The command or the pane's own program ended, or a new prompt is there. Without it, a
    /// program that reports and then dies stays as it was: watch the process where possible.
    CommandEnd,
    /// A full reset of the terminal.
    Reset,
}

#[derive(Debug, Default)]
pub struct Activity {
    looking: bool,
    /// `None` while no start was told: many shells do not, or tell about prompts only.
    running: Option<bool>,
    title: String,

    /// What the program says itself. `Some` makes the inferred part below silent.
    reported: Option<State>,
    /// The user has seen `reported`.
    seen: bool,
    root: Option<State>,
    /// The root did report, so its silence later is meant.
    root_spoke: bool,
    /// The records below the root that need input, the one updated last at the end.
    waiting: Vec<String>,

    progress: Option<Instant>,
    title_changes: VecDeque<Instant>,
    working_since: Option<Instant>,
    attention: bool,
    finished: bool,
    failed: bool,

    started: Option<Instant>,
    ended: Option<Instant>,
    changed: Option<Instant>,
}

impl Activity {
    /// `program`: the pane runs a program such as an agent, and not a shell.
    pub fn new(program: bool) -> Self {
        Self {
            running: program.then_some(true),
            ..Self::default()
        }
    }

    pub fn state(&self) -> State {
        match self.reported {
            Some(state) if self.seen && state.wants_attention() => State::Idle,
            Some(state) => state,
            None if self.failed => State::Error,
            None if self.attention => State::NeedsInput,
            None if self.working_since.is_some() => State::Working,
            None if self.finished => State::Done,
            None => State::Idle,
        }
    }

    /// When the last work started, and when it ended.
    pub fn work(&self) -> (Option<Instant>, Option<Instant>) {
        (self.started, self.ended)
    }

    /// When [`state`](Self::state) changed last. The one that waits longest comes first.
    pub fn changed(&self) -> Option<Instant> {
        self.changed
    }

    /// Whether the state can change without a signal. Call [`tick`](Self::tick) each second then,
    /// and leave the computer alone otherwise.
    pub fn needs_tick(&self) -> bool {
        self.reported.is_none() && self.working_since.is_some()
    }

    /// The user looks at the pane, or stops to. What they look at needs no attention.
    pub fn look(&mut self, looking: bool, now: Instant) {
        self.watch(now, |this| {
            this.looking = looking;
            if looking {
                this.seen = true;
                (this.attention, this.finished, this.failed) = (false, false, false);
            }
            None
        });
    }

    /// Returns the state to notify the user about, if any.
    pub fn tick(&mut self, now: Instant) -> Option<State> {
        self.watch(now, |this| this.infer(now))
    }

    /// Returns the state to notify the user about, if any.
    pub fn signal(&mut self, signal: Signal<'_>, now: Instant) -> Option<State> {
        self.watch(now, |this| match signal {
            Signal::Report { id, state } => {
                this.record(id, Some(state));
                this.report(now)
            }
            Signal::Clear { id } => {
                this.record(id, None);
                this.report(now)
            }
            Signal::CommandStart => {
                this.running = Some(true);
                this.infer(now)
            }
            Signal::CommandEnd => this.end(now),
            Signal::Reset => {
                // It removes what the program reported. A result that we found ourselves stays
                // until it is seen.
                this.stop_work(now);
                *this = Self {
                    looking: this.looking,
                    running: this.running,
                    changed: this.changed,
                    started: this.started,
                    ended: this.ended,
                    finished: this.finished,
                    failed: this.failed,
                    ..Self::default()
                };
                None
            }
            Signal::Title(title) => {
                if this.title == title {
                    return None;
                }
                title.clone_into(&mut this.title);
                this.title_changes.push_back(now);
                if this.title_changes.len() > TITLE_CHANGES {
                    this.title_changes.pop_front();
                }
                this.infer(now)
            }
            _ if this.reported.is_some() => None,
            Signal::Progress => {
                this.progress = Some(now);
                (this.finished, this.failed) = (false, false);
                this.infer(now)
            }
            Signal::ProgressError => {
                this.progress = None;
                this.failed |= !this.looking;
                this.infer(now)
            }
            Signal::ProgressEnd => {
                this.progress = None;
                this.infer(now)
            }
            Signal::Notification | Signal::Bell => {
                // Each notification has its own text, but one bell is like another.
                let is_new = !this.looking && (!this.attention || signal == Signal::Notification);
                this.attention |= !this.looking;
                let ended = this.infer(now);
                if is_new {
                    Some(State::NeedsInput)
                } else {
                    ended
                }
            }
        })
    }

    fn watch(
        &mut self,
        now: Instant,
        change: impl FnOnce(&mut Self) -> Option<State>,
    ) -> Option<State> {
        let before = self.state();
        let news = change(self);
        if self.state() != before {
            self.changed = Some(now);
        }
        news
    }

    /// Sets one record, or removes it with all below it.
    fn record(&mut self, id: Option<&str>, state: Option<State>) {
        let Some(id) = id else {
            self.root = state;
            self.root_spoke |= state.is_some();
            if state.is_none() {
                self.waiting.clear();
            }
            return;
        };
        let is_below = |other: &str| {
            other
                .strip_prefix(id)
                .is_some_and(|rest| rest.starts_with('/'))
                && state.is_none()
        };
        self.waiting.retain(|other| other != id && !is_below(other));
        if state == Some(State::NeedsInput) {
            if self.waiting.len() == MAX_RECORDS {
                self.waiting.remove(0);
            }
            self.waiting.push(id.to_owned());
        }
    }

    /// The root speaks for the program. Before it does, a part that needs input counts, such as a
    /// question at the start. These are hc's rules too.
    fn report(&mut self, now: Instant) -> Option<State> {
        let state = match self.root {
            Some(state) => state,
            None if !self.waiting.is_empty() => State::NeedsInput,
            // Reports about parts only do not tell what the program does.
            None if self.reported.is_none() => return None,
            // It takes its reports back. Unless its end will be told, it can be gone.
            None if !self.root_spoke || self.running.is_none() => {
                self.stop_work(now);
                (self.reported, self.root_spoke) = (None, false);
                self.title.clear();
                self.title_changes.clear();
                return None;
            }
            None => State::Idle,
        };
        let before = self.reported.replace(state);
        if before.is_none() {
            self.forget_inferred();
        }
        if before == Some(state) {
            // Also when it was seen: the same state again is nothing new.
            return None;
        }
        // An answer to a question goes on with the same work.
        let goes_on =
            before == Some(State::NeedsInput) && self.started.is_some() && self.ended.is_none();
        if state == State::Working && !goes_on {
            (self.started, self.ended) = (Some(now), None);
        }
        match state {
            State::Done | State::Error => self.ended = Some(now),
            State::Idle => self.stop_work(now),
            State::Working | State::NeedsInput => {}
        }
        self.seen = self.looking;
        (state.wants_attention() && !self.looking).then_some(state)
    }

    /// The program is gone. What it finished stays until it is seen; its work and its questions
    /// do not.
    fn end(&mut self, now: Instant) -> Option<State> {
        self.running = self.running.and(Some(false));
        let last = self.state();
        if self.reported.take().is_some() {
            self.stop_work(now);
            self.finished = last == State::Done;
            self.failed = last == State::Error;
        }
        (self.root, self.root_spoke) = (None, false);
        self.waiting.clear();
        self.progress = None;
        self.title.clear();
        self.title_changes.clear();
        self.infer(now)
    }

    fn stop_work(&mut self, now: Instant) {
        if self.started.is_some() {
            self.ended.get_or_insert(now);
        }
    }

    fn forget_inferred(&mut self) {
        self.progress = None;
        self.working_since = None;
        (self.attention, self.finished, self.failed) = (false, false, false);
    }

    /// Whether signs of work are there, for programs that do not report.
    fn infer(&mut self, now: Instant) -> Option<State> {
        if self.reported.is_some() {
            return None;
        }
        let is_within = |since: Instant, limit| now.saturating_duration_since(since) <= limit;
        self.title_changes.retain(|at| is_within(*at, TITLE_WINDOW));
        let runs = self.running == Some(true);
        let progress = self
            .progress
            .is_some_and(|at| runs || is_within(at, PROGRESS_LIFE));
        let titles = self.title_changes.len() == TITLE_CHANGES || has_spinner(&self.title);
        let works = progress || (titles && self.running != Some(false));

        match (works, self.working_since) {
            (true, None) => {
                self.working_since = Some(now);
                (self.started, self.ended) = (Some(now), None);
                (self.finished, self.failed) = (false, false);
                None
            }
            (false, Some(since)) => {
                self.working_since = None;
                self.ended = Some(now);
                let is_short = now.saturating_duration_since(since) < SHORT_WORK;
                if is_short || self.looking || self.attention {
                    return None;
                }
                self.finished = true;
                Some(if self.failed {
                    State::Error
                } else {
                    State::Done
                })
            }
            _ => None,
        }
    }
}

/// Claude Code, Codex and many others turn Braille dots at the start of the title while they work.
fn has_spinner(title: &str) -> bool {
    title.starts_with(|c| matches!(c, '\u{2801}'..='\u{28ff}'))
}
