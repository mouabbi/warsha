use warsha_core::history::{History, Way};
use warsha_core::layout::PaneId;

fn after(panes: &[u64]) -> History {
    let mut history = History::default();
    for pane in panes {
        history.visit(PaneId(*pane));
    }
    history
}

fn step(history: &mut History, way: Way) -> Option<u64> {
    let pane = history.step(way, |_| true)?;
    // The window tells it at each picture.
    history.visit(pane);
    history.visit(pane);
    Some(pane.0)
}

#[test]
fn it_goes_back_and_forward() {
    let mut history = after(&[1, 2, 2, 3]);
    assert_eq!(step(&mut history, Way::Forward), None);
    assert_eq!(step(&mut history, Way::Back), Some(2));
    assert_eq!(step(&mut history, Way::Back), Some(1));
    assert_eq!(step(&mut history, Way::Back), None);
    assert_eq!(step(&mut history, Way::Forward), Some(2));
    // Another way from here: the old one is gone, as in a browser.
    history.visit(PaneId(4));
    assert_eq!(step(&mut history, Way::Forward), None);
    assert_eq!(step(&mut history, Way::Back), Some(2));
}

#[test]
fn closed_terminals_are_left_out() {
    let mut history = after(&[1, 3, 2, 3]);
    let is_open = |pane: PaneId| pane != PaneId(2);
    // Not to the same terminal again.
    assert_eq!(history.next(Way::Back, is_open), Some(PaneId(1)));
    assert_eq!(history.step(Way::Back, is_open), Some(PaneId(1)));
    assert_eq!(history.next(Way::Back, is_open), None);
}

#[test]
fn it_does_not_grow_forever() {
    let mut history = after(&(1..=1000).collect::<Vec<_>>());
    let mut steps = 0;
    while step(&mut history, Way::Back).is_some() {
        steps += 1;
    }
    assert_eq!(steps, 99);
    assert_eq!(step(&mut History::default(), Way::Back), None);
}
