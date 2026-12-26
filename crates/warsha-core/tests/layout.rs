//! Split layouts: Govi's rules one by one, then 100,000 random operations.

use std::collections::BTreeSet;

use warsha_core::layout::{
    Axis, History, Layout, LayoutError, MIN_PANE, PaneId, Rect, Side, Snapshot,
};

const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];
const AREA: Rect = Rect {
    left: 0.0,
    top: 0.0,
    right: 1200.0,
    bottom: 800.0,
};

fn p(n: u64) -> PaneId {
    PaneId(n)
}

/// Pane 1, then each `(at, new, side)`.
fn layout(splits: &[(u64, u64, Side)]) -> Layout {
    let mut layout = Layout::new(p(1));
    for (at, new, side) in splits {
        layout.split(p(*at), p(*new), *side).expect("a valid split");
    }
    layout
}

fn ids(layout: &Layout) -> Vec<u64> {
    layout.panes().iter().map(|p| p.0).collect()
}

fn area_of(layout: &Layout, pane: u64) -> [f64; 4] {
    let r = layout
        .areas(AREA)
        .into_iter()
        .find(|(id, _)| *id == p(pane))
        .expect("the pane has an area")
        .1;
    [r.left, r.top, r.right, r.bottom].map(|v| (v * 1000.0).round() / 1000.0)
}

#[test]
fn split_puts_the_new_pane_on_the_given_side() {
    for (side, panes, new_area) in [
        (Side::Left, [2, 1], [0.0, 0.0, 600.0, 800.0]),
        (Side::Right, [1, 2], [600.0, 0.0, 1200.0, 800.0]),
        (Side::Top, [2, 1], [0.0, 0.0, 1200.0, 400.0]),
        (Side::Bottom, [1, 2], [0.0, 400.0, 1200.0, 800.0]),
    ] {
        let layout = layout(&[(1, 2, side)]);
        assert_eq!(ids(&layout), panes);
        assert_eq!(area_of(&layout, 2), new_area);
    }
}

#[test]
fn wrong_panes_are_refused_and_change_nothing() {
    let mut l = layout(&[(1, 2, Side::Right)]);
    let before = l.clone();
    assert_eq!(
        l.split(p(9), p(3), Side::Left),
        Err(LayoutError::UnknownPane(p(9)))
    );
    assert_eq!(
        l.split(p(1), p(2), Side::Left),
        Err(LayoutError::DuplicatePane(p(2)))
    );
    assert_eq!(l.close(p(9)), Err(LayoutError::UnknownPane(p(9))));
    assert_eq!(l.toggle_zoom(p(9)), Err(LayoutError::UnknownPane(p(9))));
    assert_eq!(
        l.resize(p(9), Side::Left, 5.0, AREA),
        Err(LayoutError::UnknownPane(p(9)))
    );
    assert_eq!(l, before);
}

#[test]
fn close_gives_the_room_to_the_neighbour_and_moves_the_focus() {
    // 1 | (2 / 3)
    let start = layout(&[(1, 2, Side::Right), (2, 3, Side::Bottom)]);
    let mut l = start.clone();
    assert_eq!(l.close(p(3)), Ok(Some(p(2))), "the previous pane");
    assert_eq!(area_of(&l, 2), [600.0, 0.0, 1200.0, 800.0]);
    let mut l = start;
    assert_eq!(
        l.close(p(1)),
        Ok(Some(p(2))),
        "the next pane, as there is none before"
    );
    assert_eq!(area_of(&l, 2), [0.0, 0.0, 1200.0, 400.0]);
    assert_eq!(l.close(p(2)), Ok(Some(p(3))));
    assert_eq!(l.close(p(3)), Ok(None));
    assert!(l.is_empty() && l.areas(AREA).is_empty());
}

#[test]
fn equalize_counts_the_panes_in_the_same_direction() {
    // 1 | 2 | (3 / 4): three columns, the last with two rows.
    let mut l = layout(&[
        (1, 2, Side::Right),
        (2, 3, Side::Right),
        (3, 4, Side::Bottom),
    ]);
    l.equalize();
    assert_eq!(area_of(&l, 1), [0.0, 0.0, 400.0, 800.0]);
    assert_eq!(area_of(&l, 2), [400.0, 0.0, 800.0, 800.0]);
    assert_eq!(area_of(&l, 3), [800.0, 0.0, 1200.0, 400.0]);
    assert_eq!(area_of(&l, 4), [800.0, 400.0, 1200.0, 800.0]);
}

#[test]
fn resize_moves_the_nearest_divider_of_that_direction() {
    // 1 | (2 / 3)
    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Bottom)]);
    assert_eq!(l.resize(p(3), Side::Left, 120.0, AREA), Ok(true));
    assert_eq!(area_of(&l, 1), [0.0, 0.0, 480.0, 800.0]);
    assert_eq!(l.resize(p(3), Side::Bottom, 80.0, AREA), Ok(true));
    assert_eq!(area_of(&l, 3), [480.0, 480.0, 1200.0, 800.0]);
    // The size that counts is that of the split, not of the window.
    let mut inner = layout(&[(1, 2, Side::Right), (2, 3, Side::Right)]);
    inner.resize(p(2), Side::Right, 60.0, AREA).unwrap();
    assert_eq!(area_of(&inner, 2), [600.0, 0.0, 960.0, 800.0]);
    // A tenth always stays.
    l.resize(p(1), Side::Left, 1e9, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 120.0);
    l.resize(p(1), Side::Right, 1e9, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 1080.0);
    // No divider in that direction, or no area yet: nothing moves.
    let before = l.clone();
    assert_eq!(l.resize(p(1), Side::Top, 50.0, AREA), Ok(false));
    assert_eq!(
        l.resize(p(1), Side::Left, 0.0, Rect::new(0.0, 0.0)),
        Ok(true)
    );
    assert_eq!(l, before);
}

#[test]
fn dragging_a_divider_keeps_a_minimum_on_both_sides() {
    // 1 | (2 / 3)
    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Bottom)]);
    let dividers = l.dividers(AREA);
    assert_eq!(dividers.len(), 2);
    assert_eq!(
        (dividers[0].axis, dividers[0].position),
        (Axis::Horizontal, 600.0)
    );
    assert_eq!(
        (dividers[1].axis, dividers[1].position),
        (Axis::Vertical, 400.0)
    );
    assert_eq!(dividers[1].area.left, 600.0);

    l.drag_divider(&dividers[1].path, 300.0, AREA).unwrap();
    assert_eq!(area_of(&l, 3), [600.0, 300.0, 1200.0, 800.0]);
    l.drag_divider(&dividers[0].path, -50.0, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], MIN_PANE);
    l.drag_divider(&dividers[0].path, 5000.0, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 1200.0 - MIN_PANE);
    l.drag_divider(&dividers[0].path, f64::NAN, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 1200.0 - MIN_PANE);
    // Too narrow for two minimums: share it.
    let narrow = Rect::new(200.0, 800.0);
    l.drag_divider(&dividers[0].path, 10.0, narrow).unwrap();
    assert_eq!(area_of(&l, 1)[2], 600.0);

    l.close(p(3)).unwrap();
    assert_eq!(
        l.drag_divider(&dividers[1].path, 1.0, AREA),
        Err(LayoutError::UnknownDivider)
    );
}

#[test]
fn zoom_shows_one_pane_until_the_layout_changes() {
    let mut l = Layout::new(p(1));
    l.toggle_zoom(p(1)).unwrap();
    assert_eq!(l.zoomed(), None, "a single pane has all the room already");

    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Right)]);
    l.toggle_zoom(p(2)).unwrap();
    assert_eq!(l.visible(AREA), [(p(2), AREA)]);
    assert_eq!(l.areas(AREA).len(), 3);
    l.close(p(3)).unwrap();
    assert_eq!(
        l.zoomed(),
        Some(p(2)),
        "closing another pane keeps the zoom"
    );
    l.toggle_zoom(p(1)).unwrap();
    assert_eq!(l.zoomed(), Some(p(1)));
    l.toggle_zoom(p(1)).unwrap();
    assert_eq!(l.zoomed(), None);
    l.toggle_zoom(p(1)).unwrap();
    l.split(p(1), p(4), Side::Top).unwrap();
    assert_eq!(l.zoomed(), None, "a new pane must be visible");
    l.toggle_zoom(p(4)).unwrap();
    l.close(p(4)).unwrap();
    assert_eq!(l.zoomed(), None);
}

#[test]
fn focus_moves_to_the_nearest_pane_on_that_side() {
    // (1 / 4) | 2 | (3 / 5)
    let l = layout(&[
        (1, 2, Side::Right),
        (2, 3, Side::Right),
        (1, 4, Side::Bottom),
        (3, 5, Side::Bottom),
    ]);
    let from = |pane, side| l.neighbour(p(pane), side).map(|p| p.0);
    assert_eq!(from(1, Side::Right), Some(2));
    assert_eq!(from(4, Side::Right), Some(2));
    assert_eq!(from(2, Side::Right), Some(3));
    assert_eq!(from(2, Side::Left), Some(1));
    assert_eq!(from(5, Side::Left), Some(2));
    assert_eq!(from(5, Side::Top), Some(3));
    assert_eq!(from(1, Side::Bottom), Some(4));
    assert_eq!(from(1, Side::Left), None);
    assert_eq!(from(2, Side::Top), None);
    assert_eq!(from(9, Side::Left), None);
}

#[test]
fn undo_and_redo_go_through_the_same_states() {
    let mut history = History::default();
    let mut now = Snapshot {
        layout: Layout::new(p(1)),
        focus: Some(p(1)),
    };
    let mut states = vec![now.clone()];
    for n in 2..5 {
        history.record(now.clone());
        now.layout.split(p(n - 1), p(n), Side::Right).unwrap();
        now.focus = Some(p(n));
        states.push(now.clone());
    }
    for expected in states.iter().rev().skip(1) {
        now = history.undo(now).unwrap();
        assert_eq!(&now, expected);
    }
    assert_eq!(history.undo(now.clone()), None);
    for expected in &states[1..] {
        now = history.redo(now).unwrap();
        assert_eq!(&now, expected);
    }
    assert_eq!(history.redo(now.clone()), None);

    // A new change ends redo.
    now = history.undo(now).unwrap();
    history.record(now.clone());
    now.layout.equalize();
    assert_eq!(history.redo(now.clone()), None);

    // The program of pane 3 has ended, so no state may bring it back.
    now.layout.close(p(3)).unwrap();
    history.forget(p(3));
    while let Some(before) = history.undo(now) {
        assert!(!before.layout.contains(p(3)));
        now = before;
    }
}

#[test]
fn history_does_not_grow_without_limit() {
    let mut history = History::default();
    let now = Snapshot {
        layout: Layout::new(p(1)),
        focus: None,
    };
    for _ in 0..1000 {
        history.record(now.clone());
    }
    assert_eq!(std::iter::from_fn(|| history.undo(now.clone())).count(), 50);
}

/// A small generator, so that a failure at a given step can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Every pane exactly once, all of them visible, and together they fill the area exactly.
fn check(layout: &Layout, expected: &BTreeSet<PaneId>, step: usize) {
    let panes = layout.panes();
    assert_eq!(panes.len(), expected.len(), "step {step}");
    assert_eq!(
        &panes.iter().copied().collect::<BTreeSet<_>>(),
        expected,
        "step {step}"
    );
    if let Some(zoomed) = layout.zoomed() {
        assert!(expected.contains(&zoomed) && panes.len() > 1, "step {step}");
    }
    let areas = layout.areas(AREA);
    assert_eq!(
        areas.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
        panes,
        "step {step}"
    );
    let mut total = 0.0;
    for (i, (_, a)) in areas.iter().enumerate() {
        assert!(a.width() > 0.0 && a.height() > 0.0, "step {step}: {a:?}");
        total += a.width() * a.height();
        for (_, b) in &areas[i + 1..] {
            let apart =
                a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;
            assert!(apart, "step {step}: {a:?} {b:?}");
        }
    }
    if !areas.is_empty() {
        assert!((total - 960_000.0).abs() < 1e-3, "step {step}: {total}");
    }
    assert_eq!(
        layout.dividers(AREA).len(),
        panes.len().saturating_sub(1),
        "step {step}"
    );
}

#[test]
fn a_hundred_thousand_random_operations_lose_no_pane() {
    let mut random = Random(0x5eed);
    let mut layout = Layout::new(p(0));
    let mut history = History::default();
    let mut expected = BTreeSet::from([p(0)]);
    let mut next = 1;
    let mut counts = [0; 9];
    for step in 0..100_000 {
        let panes: Vec<_> = expected.iter().copied().collect();
        if panes.is_empty() {
            history.clear();
            layout = Layout::new(p(next));
            expected.insert(p(next));
            next += 1;
            continue;
        }
        let pane = panes[random.below(panes.len())];
        let side = SIDES[random.below(4)];
        let before = Snapshot {
            layout: layout.clone(),
            focus: None,
        };
        let operation = random.below(9);
        counts[operation] += 1;
        match operation {
            0 | 1 if panes.len() < 16 => {
                history.record(before);
                layout.split(pane, p(next), side).unwrap();
                expected.insert(p(next));
                next += 1;
            }
            0..=2 => {
                history.record(before);
                let focus = layout.close(pane).unwrap();
                expected.remove(&pane);
                assert_eq!(focus.is_some(), !expected.is_empty(), "step {step}");
                assert!(focus.is_none_or(|f| expected.contains(&f)), "step {step}");
                if random.below(2) == 0 {
                    history.forget(pane);
                }
            }
            3 => {
                let by = random.below(3000) as f64;
                layout.resize(pane, side, by, AREA).unwrap();
            }
            4 => {
                let dividers = layout.dividers(AREA);
                if !dividers.is_empty() {
                    let position = random.below(1400) as f64 - 100.0;
                    let divider = &dividers[random.below(dividers.len())];
                    layout.drag_divider(&divider.path, position, AREA).unwrap();
                }
            }
            5 => layout.equalize(),
            6 => layout.toggle_zoom(pane).unwrap(),
            7 | 8 => {
                let change = if operation == 7 {
                    history.undo(before)
                } else {
                    history.redo(before)
                };
                if let Some(state) = change {
                    layout = state.layout;
                    expected = layout.panes().into_iter().collect();
                }
            }
            _ => unreachable!(),
        }
        check(&layout, &expected, step);
        if let Some(neighbour) = layout.neighbour(pane, side) {
            assert!(
                neighbour != pane && expected.contains(&neighbour),
                "step {step}"
            );
        }
    }
    assert!(counts.iter().all(|n| *n > 5000), "{counts:?}");
}
