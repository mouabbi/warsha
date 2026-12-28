use proptest::prelude::*;
use warsha_core::layout::{PaneId, Rect, Side};
use warsha_core::spaces::{Closed, Spaces, sidebar_width};

fn area() -> Rect {
    Rect::new(1000.0, 800.0)
}

#[test]
fn a_new_window_has_one_terminal_with_the_focus() {
    let spaces = Spaces::new();
    assert_eq!(spaces.list().len(), 1);
    assert_eq!(spaces.active(), Some(PaneId(1)));
}

#[test]
fn closing_the_last_terminal_of_a_workspace_shows_another_one() {
    let mut spaces = Spaces::new();
    let second = spaces.add();
    let third = spaces.add();
    // One that is not shown changes nothing for the user.
    assert_eq!(spaces.close(PaneId(1)), Closed::Beside);
    assert_eq!(spaces.active(), Some(third));
    assert_eq!(spaces.close(third), Closed::Focus(second));
    assert_eq!(spaces.close(second), Closed::Last);
    assert_eq!(spaces.active(), None);
}

#[test]
fn an_answer_that_comes_late_closes_nothing_else() {
    let mut spaces = Spaces::new();
    let new = spaces.split(PaneId(1), Side::Right, area());
    let new = new.expect("there is room");
    assert_eq!(spaces.close(new), Closed::Focus(PaneId(1)));
    assert_eq!(spaces.close(new), Closed::Unknown);
    let other = spaces.split(PaneId(1), Side::Right, area());
    assert_ne!(other, Some(new), "numbers are never used twice");
}

#[test]
fn a_split_needs_room_and_the_workspace_shown() {
    let mut spaces = Spaces::new();
    let small = Rect::new(239.0, 800.0);
    assert_eq!(spaces.split(PaneId(1), Side::Right, small), None);
    assert!(spaces.split(PaneId(1), Side::Bottom, small).is_some());
    spaces.add();
    assert_eq!(spaces.split(PaneId(1), Side::Bottom, area()), None);
}

#[test]
fn the_focus_never_goes_to_a_hidden_terminal() {
    let mut spaces = Spaces::new();
    let right = spaces.split(PaneId(1), Side::Right, area());
    let right = right.expect("there is room");
    spaces.zoom(right);
    assert_eq!(spaces.neighbour(Side::Left), Some(PaneId(1)));
    assert!(spaces.focus(PaneId(1)));
    let shown = spaces.shown().expect("it is open");
    assert_eq!((shown.layout.zoomed(), shown.active), (None, PaneId(1)));
}

#[test]
fn the_sidebar_keeps_a_width_that_can_be_read() {
    assert_eq!(sidebar_width(228.0, 1400.0), 228.0);
    assert_eq!(sidebar_width(900.0, 1000.0), 280.0);
    assert_eq!(sidebar_width(10.0, 1000.0), 170.0);
    assert_eq!(sidebar_width(228.0, 480.0), 170.0);
}

proptest! {
    #[test]
    fn the_pane_with_the_focus_can_always_be_seen(
        steps in proptest::collection::vec((0..6u8, any::<prop::sample::Index>()), 1..60)
    ) {
        let mut spaces = Spaces::new();
        let mut open = vec![PaneId(1)];
        for (step, index) in steps {
            let pane = open[index.index(open.len())];
            let before = spaces.active();
            match step {
                0 => open.push(spaces.add()),
                1 => open.extend(spaces.split(pane, Side::Right, area())),
                2 => open.extend(spaces.split(pane, Side::Bottom, area())),
                3 => spaces.zoom(pane),
                4 => prop_assert!(spaces.focus(pane)),
                _ => {
                    let closed = spaces.close(pane);
                    open.retain(|p| *p != pane);
                    let expected = match spaces.active() {
                        None => Closed::Last,
                        Some(next) if before == Some(pane) => Closed::Focus(next),
                        next => {
                            prop_assert_eq!(next, before);
                            Closed::Beside
                        }
                    };
                    prop_assert_eq!(closed, expected);
                }
            }
            let mut listed: Vec<_> = spaces.list().iter().flat_map(|s| s.layout.panes()).collect();
            listed.sort();
            open.sort();
            prop_assert_eq!(&listed, &open);
            let Some(shown) = spaces.shown() else {
                prop_assert!(open.is_empty());
                return Ok(());
            };
            let visible = shown.layout.visible(area());
            prop_assert!(visible.iter().any(|(pane, _)| *pane == shown.active));
        }
    }
}
