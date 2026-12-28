use std::time::{Duration, Instant};

use proptest::prelude::*;
use warsha_core::activity::{Activity, Signal, State};

/// A pane with a clock that the test moves.
struct Pane {
    activity: Activity,
    start: Instant,
    now: Instant,
    news: Vec<State>,
}

impl Pane {
    fn new(program: bool) -> Self {
        let now = Instant::now();
        Self {
            activity: Activity::new(program),
            start: now,
            now,
            news: Vec::new(),
        }
    }

    fn agent() -> Self {
        Self::new(true)
    }

    fn shell() -> Self {
        Self::new(false)
    }

    fn send(&mut self, signal: Signal<'_>) -> State {
        self.news.extend(self.activity.signal(signal, self.now));
        self.activity.state()
    }

    fn report(&mut self, state: State) -> State {
        self.send(Signal::Report { id: None, state })
    }

    /// Time passes in steps of a tenth of a second, and the app looks after the pane each second.
    fn wait(&mut self, seconds: f64) -> State {
        for step in 1..=(seconds * 10.0).round() as u32 {
            self.now += Duration::from_millis(100);
            if step.is_multiple_of(10) && self.activity.needs_tick() {
                self.news.extend(self.activity.tick(self.now));
            }
        }
        self.activity.state()
    }

    fn look(&mut self, looking: bool) -> State {
        self.activity.look(looking, self.now);
        self.activity.state()
    }

    fn work(&self) -> (Option<u64>, Option<u64>) {
        let seconds = |at: Option<Instant>| at.map(|at| (at - self.start).as_secs());
        let (started, ended) = self.activity.work();
        (seconds(started), seconds(ended))
    }

    fn news(&mut self) -> Vec<State> {
        std::mem::take(&mut self.news)
    }
}

use State::{Done, Error, Idle, NeedsInput, Working};

/// The test of Govi's `GoviReportedActivity`.
#[test]
fn reports_are_followed() {
    let mut pane = Pane::agent();
    assert_eq!(pane.report(Working), Working);
    pane.wait(5.0);
    assert_eq!(pane.report(NeedsInput), NeedsInput);
    assert_eq!(pane.work(), (Some(0), None));
    pane.look(true);
    assert_eq!(pane.look(false), Idle);
    pane.wait(1.0);
    assert_eq!(
        pane.report(NeedsInput),
        Idle,
        "the same again does not bring back what was seen"
    );
    pane.wait(2.0);
    assert_eq!(pane.report(Working), Working);
    assert_eq!(
        pane.work(),
        (Some(0), None),
        "an answer does not start new work"
    );
    pane.wait(2.0);
    assert_eq!(pane.report(Done), Done);
    assert_eq!(pane.work(), (Some(0), Some(10)));
    pane.look(true);
    pane.look(false);
    pane.wait(2.0);
    assert_eq!(pane.report(Done), Idle);
    assert_eq!(pane.work(), (Some(0), Some(10)));
    pane.wait(8.0);
    pane.report(Working);
    assert_eq!(pane.work(), (Some(20), None));
    pane.wait(1.0);
    assert_eq!(pane.report(Error), Error);
    assert_eq!(pane.news(), [NeedsInput, Done, Error]);
}

#[test]
fn what_the_user_looks_at_needs_no_attention() {
    let mut pane = Pane::agent();
    pane.look(true);
    for state in [NeedsInput, Done, Error] {
        assert_eq!(pane.report(state), Idle);
    }
    assert_eq!(pane.report(Working), Working);
    pane.report(Idle);
    pane.send(Signal::Reset);
    assert_eq!(pane.send(Signal::Bell), Idle);
    pane.send(Signal::Progress);
    pane.wait(10.0);
    assert_eq!(pane.send(Signal::ProgressError), Idle);
    assert_eq!(pane.look(false), Idle, "nothing comes up later");
    assert_eq!(pane.news(), []);
}

#[test]
fn a_program_that_reports_is_the_only_source() {
    let mut pane = Pane::agent();
    pane.send(Signal::Bell);
    pane.news();
    assert_eq!(pane.report(Working), Working, "older signs are forgotten");
    for signal in [
        Signal::Bell,
        Signal::Notification,
        Signal::ProgressError,
        Signal::ProgressEnd,
    ] {
        assert_eq!(pane.send(signal), Working);
    }
    pane.report(Done);
    pane.look(true);
    pane.look(false);
    pane.send(Signal::Progress);
    pane.send(Signal::Title("⠋ thinking"));
    assert_eq!(pane.wait(30.0), Idle, "an old spinner does not wake it up");
    assert!(!pane.activity.needs_tick());
    assert_eq!(pane.send(Signal::Clear { id: None }), Idle);
    assert_eq!(
        pane.send(Signal::Bell),
        Idle,
        "it still is the program that reports"
    );
    assert_eq!(pane.news(), [Done]);
    // The next program does not report.
    pane.send(Signal::CommandEnd);
    pane.send(Signal::CommandStart);
    pane.send(Signal::Title("vim"));
    assert_eq!(pane.send(Signal::Bell), NeedsInput);
}

#[test]
fn the_root_speaks_for_its_parts() {
    fn report(id: &str, state: State) -> Signal<'_> {
        Signal::Report {
            id: Some(id),
            state,
        }
    }
    fn clear(id: &str) -> Signal<'_> {
        Signal::Clear { id: Some(id) }
    }
    let mut pane = Pane::agent();
    assert_eq!(pane.send(report("build", Error)), Idle);
    assert_eq!(
        pane.send(Signal::Progress),
        Working,
        "the program itself did not report"
    );
    assert_eq!(pane.send(report("start/trust", NeedsInput)), NeedsInput);
    assert_eq!(pane.send(clear("start")), Idle);
    assert_eq!(pane.send(report("a", NeedsInput)), NeedsInput);
    assert_eq!(pane.send(report("ab", NeedsInput)), NeedsInput);
    assert_eq!(pane.send(clear("a")), NeedsInput, "`ab` is not below `a`");
    assert_eq!(pane.send(report("ab", Working)), Idle);
    pane.send(report("a/b", NeedsInput));
    assert_eq!(
        pane.send(report("a", Working)),
        NeedsInput,
        "only `clear` removes what is below"
    );
    assert_eq!(pane.report(Working), Working);
    assert_eq!(pane.send(report("c", NeedsInput)), Working);
    assert_eq!(
        pane.send(Signal::Clear { id: None }),
        Idle,
        "all records are gone"
    );
    assert_eq!(pane.send(report("d", Done)), Idle);

    // The one updated longest ago makes room.
    for n in 0..257 {
        pane.send(report(&n.to_string(), NeedsInput));
        pane.send(report("0", NeedsInput));
    }
    for n in 2..257 {
        pane.send(clear(&n.to_string()));
    }
    assert_eq!(pane.activity.state(), NeedsInput);
    assert_eq!(pane.send(clear("0")), Idle);
}

#[test]
fn a_result_outlives_its_program_and_a_question_does_not() {
    for (state, after) in [
        (Done, Done),
        (Error, Error),
        (NeedsInput, Idle),
        (Working, Idle),
        (Idle, Idle),
    ] {
        let mut pane = Pane::shell();
        pane.send(Signal::CommandStart);
        pane.report(state);
        pane.news();
        pane.wait(5.0);
        assert_eq!(pane.send(Signal::CommandEnd), after, "{state:?}");
        assert_eq!(pane.send(Signal::CommandEnd), after, "an empty prompt");
        assert_eq!(pane.news(), [], "this is no news");
        pane.send(Signal::CommandStart);
        assert_eq!(pane.send(Signal::Progress), Working);
    }
    let mut pane = Pane::agent();
    pane.report(Done);
    pane.look(true);
    pane.look(false);
    assert_eq!(pane.send(Signal::CommandEnd), Idle, "it was seen");
    pane.report(Error);
    assert_eq!(pane.send(Signal::Reset), Idle);
}

#[test]
fn a_reset_keeps_a_result_that_was_not_reported() {
    let mut pane = Pane::agent();
    pane.send(Signal::Progress);
    pane.wait(5.0);
    assert_eq!(pane.send(Signal::ProgressEnd), Done);
    assert_eq!(pane.send(Signal::Reset), Done);
    pane.look(true);
    assert_eq!(pane.activity.state(), Idle);
}

#[test]
fn old_signs_do_not_come_back_when_a_program_ends() {
    for signal in [Signal::Progress, Signal::Bell] {
        let mut pane = Pane::agent();
        pane.send(signal);
        pane.wait(10.0);
        pane.report(Working);
        pane.news();
        assert_eq!(pane.send(Signal::CommandEnd), Idle, "{signal:?}");
        assert_eq!(pane.news(), []);
    }
    let mut pane = Pane::agent();
    for title in ["a", "b", "c"] {
        pane.send(Signal::Title(title));
    }
    pane.send(Signal::CommandEnd);
    assert_eq!(pane.send(Signal::CommandStart), Idle);
}

#[test]
fn short_work_is_not_worth_a_message() {
    for (seconds, state, news) in [(2.9, Idle, vec![]), (3.0, Done, vec![Done])] {
        let mut pane = Pane::agent();
        assert_eq!(pane.send(Signal::Progress), Working);
        assert!(pane.activity.needs_tick());
        pane.wait(seconds);
        assert_eq!(pane.send(Signal::ProgressEnd), state);
        assert!(!pane.activity.needs_tick());
        assert_eq!(pane.news(), news);
    }
}

#[test]
fn progress_can_fail() {
    let mut pane = Pane::agent();
    pane.send(Signal::Progress);
    pane.wait(5.0);
    assert_eq!(pane.send(Signal::ProgressError), Error);
    assert_eq!(pane.work(), (Some(0), Some(5)));
    assert_eq!(pane.news(), [Error]);
    assert_eq!(pane.send(Signal::Progress), Working, "it goes on");
    pane.wait(1.0);
    assert_eq!(pane.send(Signal::ProgressError), Error);
    assert_eq!(pane.send(Signal::Title("⠋")), Working, "also by its title");
}

#[test]
fn progress_without_a_program_expires() {
    let mut agent = Pane::agent();
    agent.send(Signal::Progress);
    assert_eq!(agent.wait(600.0), Working);

    let mut shell = Pane::shell();
    shell.send(Signal::Progress);
    assert_eq!(shell.wait(15.0), Working);
    assert_eq!(shell.wait(1.0), Done);

    // With a shell that tells when the program ends, nobody has to wait.
    let mut shell = Pane::shell();
    shell.send(Signal::CommandStart);
    shell.send(Signal::Progress);
    assert_eq!(shell.wait(60.0), Working);
    assert_eq!(shell.send(Signal::CommandEnd), Done);
}

#[test]
fn moving_titles_are_work() {
    let mut pane = Pane::agent();
    for (wait, title, state) in [
        (0.0, "a", Idle),
        (1.0, "b", Idle),
        (1.0, "b", Idle),
        (3.1, "c", Idle),
        (0.5, "d", Idle),
        (0.5, "e", Working),
    ] {
        pane.wait(wait);
        assert_eq!(pane.send(Signal::Title(title)), state, "{title}");
    }
    assert_eq!(pane.wait(3.0), Working);
    assert_eq!(pane.wait(1.0), Done, "the first of the three is too old");

    pane.send(Signal::Title("⠂ Fix login"));
    assert_eq!(pane.wait(60.0), Working, "a spinner alone is enough");
    assert_eq!(pane.send(Signal::Title("✳ Fix login")), Done);
    assert_eq!(
        pane.send(Signal::Title("\u{2800}")),
        Done,
        "an empty Braille letter is no spinner"
    );
}

#[test]
fn titles_of_a_shell_are_no_work() {
    let mut pane = Pane::shell();
    pane.send(Signal::CommandStart);
    pane.send(Signal::CommandEnd);
    for title in ["a", "b", "c", "⠋"] {
        assert_eq!(pane.send(Signal::Title(title)), Idle);
    }
    assert_eq!(pane.send(Signal::CommandStart), Working);
    // A shell that does not tell when programs run.
    let mut pane = Pane::shell();
    assert_eq!(pane.send(Signal::Title("⠋")), Working);
}

#[test]
fn a_bell_asks_once_until_it_is_seen() {
    let mut pane = Pane::agent();
    pane.send(Signal::Progress);
    pane.wait(5.0);
    assert_eq!(pane.send(Signal::Bell), NeedsInput);
    pane.send(Signal::Bell);
    assert_eq!(pane.news(), [NeedsInput]);
    pane.send(Signal::Notification);
    assert_eq!(
        pane.send(Signal::ProgressEnd),
        NeedsInput,
        "no second message for the end"
    );
    assert_eq!(
        pane.news(),
        [NeedsInput],
        "a notification has a text of its own"
    );
    assert_eq!(pane.look(true), Idle);
    pane.look(false);
    pane.wait(1.0);
    assert_eq!(pane.send(Signal::Notification), NeedsInput);
    assert_eq!(pane.news(), [NeedsInput]);
    assert_eq!(pane.activity.changed(), Some(pane.now));
    pane.wait(1.0);
    pane.send(Signal::Bell);
    assert!(
        pane.activity.changed() < Some(pane.now),
        "it waits since the first"
    );
}

#[test]
fn work_times_belong_to_the_work() {
    let mut pane = Pane::agent();
    pane.report(Working);
    pane.wait(10.0);
    pane.report(Done);
    pane.wait(60.0);
    pane.report(NeedsInput);
    pane.wait(100.0);
    pane.report(Working);
    assert_eq!(pane.work(), (Some(170), None), "the earlier work was done");
    pane.wait(5.0);
    pane.send(Signal::CommandEnd);
    assert_eq!(
        pane.work(),
        (Some(170), Some(175)),
        "nothing works without its program"
    );

    let mut pane = Pane::agent();
    let id = Some("start");
    pane.send(Signal::Report {
        id,
        state: NeedsInput,
    });
    pane.wait(2.0);
    pane.report(Working);
    assert_eq!(
        pane.work(),
        (Some(2), None),
        "a question can come before any work"
    );
    pane.wait(2.0);
    pane.report(Idle);
    pane.wait(2.0);
    pane.send(Signal::CommandEnd);
    assert_eq!(pane.work(), (Some(2), Some(4)));
}

#[test]
fn other_signs_count_again_when_nobody_reports() {
    // A shell that tells nothing: the program can be gone.
    let mut pane = Pane::shell();
    pane.report(Working);
    assert_eq!(pane.send(Signal::Bell), Working);
    assert_eq!(pane.send(Signal::Clear { id: None }), Idle);
    assert_eq!(pane.send(Signal::Bell), NeedsInput);
    // Only a part had a question.
    let mut pane = Pane::agent();
    let id = Some("trust");
    pane.send(Signal::Report {
        id,
        state: NeedsInput,
    });
    assert_eq!(pane.send(Signal::Clear { id }), Idle);
    assert_eq!(pane.send(Signal::Progress), Working);
}

#[test]
fn a_shell_can_tell_about_prompts_only() {
    let mut pane = Pane::shell();
    pane.send(Signal::CommandEnd);
    assert_eq!(pane.send(Signal::Title("⠋")), Working);
    pane.wait(5.0);
    assert_eq!(
        pane.send(Signal::CommandEnd),
        Done,
        "a prompt is the end of it"
    );
    assert_eq!(pane.wait(5.0), Done);
    assert_eq!(
        pane.send(Signal::Title("⠋")),
        Working,
        "the same title is new work"
    );
}

#[test]
fn a_reset_forgets_the_spinner() {
    let mut pane = Pane::agent();
    pane.send(Signal::Title("⠋"));
    assert_eq!(pane.send(Signal::Reset), Idle);
    assert_eq!(pane.activity.tick(pane.now), None);
    assert_eq!(pane.activity.state(), Idle);
    assert_eq!(pane.send(Signal::Title("⠋")), Working);
}

fn state() -> impl Strategy<Value = State> {
    prop::sample::select(vec![Idle, Working, NeedsInput, Done, Error])
}

fn signal() -> impl Strategy<Value = Signal<'static>> {
    let id = || prop::sample::select(vec![None, None, Some("a"), Some("a/b")]);
    prop_oneof![
        (id(), state()).prop_map(|(id, state)| Signal::Report { id, state }),
        id().prop_map(|id| Signal::Clear { id }),
        prop::sample::select(vec![
            Signal::Progress,
            Signal::ProgressError,
            Signal::ProgressEnd,
            Signal::Notification,
            Signal::Bell,
            Signal::Title("a"),
            Signal::Title("b"),
            Signal::Title("⠋"),
            Signal::CommandStart,
            Signal::CommandEnd,
            Signal::Reset,
        ]),
    ]
}

proptest! {
    #[test]
    fn rules_that_always_hold(
        program in any::<bool>(),
        steps in prop::collection::vec((signal(), 0..200_u32, prop::option::weighted(0.2, any::<bool>())), 0..60),
    ) {
        let mut pane = Pane::new(program);
        let mut looking = false;
        for (signal, tenths, look) in steps {
            pane.wait(f64::from(tenths) / 10.0);
            if let Some(look) = look {
                looking = look;
                pane.look(look);
            }
            pane.news();
            let state = pane.send(signal);
            let news = pane.news();
            if looking {
                prop_assert!(!state.wants_attention() && news.is_empty(), "{signal:?}: {state:?}");
            }
            // An error stays visible when the program also asks for something.
            let fits = |new: &State| *new == state || (*new, state) == (NeedsInput, Error);
            prop_assert!(news.iter().all(fits), "{signal:?}: {news:?}, {state:?}");
            if let Signal::Report { id: None, state: reported } = signal {
                prop_assert!(state == reported || state == Idle);
            }
            // A pane that stays as it is needs no work from the app.
            if !pane.activity.needs_tick() {
                prop_assert_eq!(pane.wait(100.0), state);
                prop_assert_eq!((pane.activity.tick(pane.now), pane.activity.state()), (None, state));
            }
        }
    }
}

#[test]
fn a_question_counts_more_than_anything_else() {
    use State::{Done, Error, Idle, NeedsInput, Working};
    let most = |states: &[State]| State::most_urgent(states.iter().copied());
    assert_eq!(most(&[]), Idle);
    assert_eq!(most(&[Idle, Working, Idle]), Working);
    assert_eq!(most(&[Done, Working]), Done);
    assert_eq!(most(&[Error, Done]), Error);
    assert_eq!(most(&[NeedsInput, Error, Done, Working]), NeedsInput);
}
