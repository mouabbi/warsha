//! Split layouts: Govi's rules one by one, then 100,000 random operations.

use std::collections::BTreeSet;

use warsha_core::layout::{
    Axis, Divider, DropZone, History, Layout, LayoutError, MAX_PANES, MIN_PANE, PaneId, Rect, Side,
    Snapshot,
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

    l.drag_divider(dividers[1].id, 300.0, AREA).unwrap();
    assert_eq!(area_of(&l, 3), [600.0, 300.0, 1200.0, 800.0]);
    l.drag_divider(dividers[0].id, -50.0, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], MIN_PANE);
    l.drag_divider(dividers[0].id, 5000.0, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 1200.0 - MIN_PANE);
    l.drag_divider(dividers[0].id, f64::NAN, AREA).unwrap();
    assert_eq!(area_of(&l, 1)[2], 1200.0 - MIN_PANE);
    // Too narrow for two minimums: share it.
    let narrow = Rect::new(200.0, 800.0);
    l.drag_divider(dividers[0].id, 10.0, narrow).unwrap();
    assert_eq!(area_of(&l, 1)[2], 600.0);

    for bad in [
        Rect::new(f64::NAN, 800.0),
        Rect::new(f64::INFINITY, 800.0),
        Rect {
            left: f64::NAN,
            ..AREA
        },
    ] {
        l.drag_divider(dividers[0].id, 300.0, bad).unwrap();
        let width = area_of(&l, 1)[2];
        assert!(width > 0.0 && width < 1200.0);
    }

    l.close(p(3)).unwrap();
    assert_eq!(
        l.drag_divider(dividers[1].id, 1.0, AREA),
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

#[test]
fn a_divider_that_is_gone_moves_no_other() {
    // 1 | (2 / 3): without 1, the only divider left is the one between 2 and 3.
    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Bottom)]);
    let gone = l.dividers(AREA)[0].id;
    l.close(p(1)).unwrap();
    let before = l.clone();
    assert_eq!(
        l.drag_divider(gone, 600.0, AREA),
        Err(LayoutError::UnknownDivider)
    );
    assert_eq!(l, before);
}

#[test]
fn a_divider_of_a_closed_pane_is_not_the_one_that_took_its_place() {
    // 1 | 2 | 3, where all dividers have the same direction.
    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Right)]);
    let [outer, inner] = l.dividers(AREA)[..] else {
        panic!("two dividers")
    };
    l.close(p(2)).unwrap();
    let before = l.clone();
    for gone in [outer, inner] {
        assert_eq!(
            l.drag_divider(gone.id, 200.0, AREA),
            Err(LayoutError::UnknownDivider)
        );
    }
    assert_eq!(l, before);
}

#[test]
fn a_hidden_divider_does_not_move() {
    let mut l = layout(&[(1, 2, Side::Right)]);
    let divider = l.dividers(AREA)[0].id;
    l.toggle_zoom(p(1)).unwrap();
    let before = l.clone();
    assert_eq!(
        l.drag_divider(divider, 200.0, AREA),
        Err(LayoutError::UnknownDivider)
    );
    assert_eq!(l, before);
}

#[test]
fn a_layout_has_a_limit() {
    let mut l = Layout::new(p(0));
    for n in 1..MAX_PANES as u64 {
        l.split(p(n - 1), p(n), Side::Right).unwrap();
    }
    let before = l.clone();
    assert_eq!(
        l.split(p(0), p(9999), Side::Right),
        Err(LayoutError::TooManyPanes)
    );
    assert_eq!(l, before);
}

#[test]
fn zoom_ends_with_the_last_neighbour() {
    let mut l = layout(&[(1, 2, Side::Right)]);
    l.toggle_zoom(p(1)).unwrap();
    assert!(
        l.dividers(AREA).is_empty(),
        "a hidden divider cannot be dragged"
    );
    l.close(p(2)).unwrap();
    assert_eq!(l, Layout::new(p(1)));
}

#[test]
fn equalize_reaches_inner_splits_and_keeps_the_zoom() {
    // 1 | (2 / 3), with everything out of place.
    let mut l = layout(&[(1, 2, Side::Right), (2, 3, Side::Bottom)]);
    l.resize(p(1), Side::Right, 300.0, AREA).unwrap();
    l.resize(p(2), Side::Bottom, 100.0, AREA).unwrap();
    l.toggle_zoom(p(3)).unwrap();
    l.equalize();
    assert_eq!(l.zoomed(), Some(p(3)));
    l.toggle_zoom(p(3)).unwrap();
    assert_eq!(area_of(&l, 1), [0.0, 0.0, 600.0, 800.0]);
    assert_eq!(area_of(&l, 3), [600.0, 400.0, 1200.0, 800.0]);
    l.toggle_zoom(p(3)).unwrap();
    l.resize(p(3), Side::Top, 80.0, AREA).unwrap();
    assert_eq!(l.zoomed(), None, "the change must be visible");
}

#[test]
fn focus_uses_the_height_of_the_panes_too() {
    // (1 / 4) | (2 / 3): from the lower left to the lower right.
    let l = layout(&[
        (1, 2, Side::Right),
        (1, 4, Side::Bottom),
        (2, 3, Side::Bottom),
    ]);
    assert_eq!(l.neighbour(p(4), Side::Right), Some(p(3)));
    assert_eq!(l.neighbour(p(1), Side::Right), Some(p(2)));
}

#[test]
fn history_tells_which_hidden_panes_can_come_back() {
    let mut history = History::default();
    let one = Snapshot {
        layout: Layout::new(p(1)),
        focus: None,
    };
    let two = Snapshot {
        layout: layout(&[(1, 2, Side::Right)]),
        focus: None,
    };
    history.record(one.clone());
    history.undo(two.clone()).unwrap();
    assert!(history.contains(p(2)), "by redo");
    history.forget(p(2));
    assert_eq!(history.redo(one.clone()), None);

    history.record(two.clone());
    assert!(history.contains(p(2)), "by undo");
    history.clear();
    assert!(!history.contains(p(2)));
    assert_eq!(history.undo(one), None);

    // The oldest states go first.
    for n in 0..60 {
        history.record(Snapshot {
            layout: Layout::new(p(n)),
            focus: None,
        });
    }
    assert!(!history.contains(p(9)) && history.contains(p(10)) && history.contains(p(59)));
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
    let dividers = if layout.zoomed().is_some() {
        0
    } else {
        panes.len().saturating_sub(1)
    };
    assert_eq!(layout.dividers(AREA).len(), dividers, "step {step}");
}

/// The undo and redo steps as they should be, with the panes of each state.
#[derive(Default)]
struct Model {
    past: Vec<(Layout, BTreeSet<PaneId>)>,
    future: Vec<(Layout, BTreeSet<PaneId>)>,
}

/// The dragged divider is where the pointer is, and those around it did not move.
fn check_drag(layout: &Layout, before: &[Divider], dragged: &Divider, to: f64, step: usize) {
    let after = layout.dividers(AREA);
    assert_eq!(after.len(), before.len(), "step {step}");
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(old.id, new.id, "step {step}");
        if old.id == dragged.id {
            let a = dragged.area;
            let (start, end) = if old.axis == Axis::Horizontal {
                (a.left, a.right)
            } else {
                (a.top, a.bottom)
            };
            let expected = if end - start >= 2.0 * MIN_PANE {
                to.clamp(start + MIN_PANE, end - MIN_PANE)
            } else {
                (start + end) / 2.0
            };
            assert!(
                (new.position - expected).abs() < 1e-6,
                "step {step}: {new:?} {expected}"
            );
        } else if old.area == new.area {
            assert_eq!(old.position, new.position, "step {step}");
        }
    }
}

/// Runs random operations and compares every result with a separate record of what must be there.
fn run(seed: u64, steps: usize) {
    let mut random = Random(seed);
    let mut layout = Layout::new(p(0));
    let mut history = History::default();
    let mut expected = BTreeSet::from([p(0)]);
    let mut model = Model::default();
    let mut next = 1;
    let mut counts = [0; 10];
    let mut old_divider = None;
    for step in 0..steps {
        // Small layouts have the special cases, so spend most of the time there.
        let limit = [2, 3, 5, 16][step / 500 % 4];
        let panes: Vec<_> = expected.iter().copied().collect();
        if panes.is_empty() {
            history.clear();
            model = Model::default();
            layout = Layout::new(p(next));
            expected.insert(p(next));
            next += 1;
            continue;
        }
        let pane = panes[random.below(panes.len())];
        let side = SIDES[random.below(4)];
        let now = (layout.clone(), expected.clone());
        let before = Snapshot {
            layout: layout.clone(),
            focus: None,
        };
        let operation = random.below(10);
        counts[operation] += 1;
        if operation < 3 {
            history.record(before.clone());
            model.future.clear();
            model.past.push(now.clone());
            if model.past.len() > 50 {
                model.past.remove(0);
            }
        }
        match operation {
            0 | 1 if panes.len() < limit => {
                layout
                    .split(pane, p(next), side)
                    .expect("a known pane or divider");
                expected.insert(p(next));
                next += 1;
            }
            0..=2 => {
                let focus = layout.close(pane).expect("a known pane or divider");
                expected.remove(&pane);
                assert_eq!(focus.is_some(), !expected.is_empty(), "step {step}");
                assert!(focus.is_none_or(|f| expected.contains(&f)), "step {step}");
                if random.below(2) == 0 {
                    history.forget(pane);
                    model.past.retain(|(_, panes)| !panes.contains(&pane));
                    model.future.retain(|(_, panes)| !panes.contains(&pane));
                    assert!(!history.contains(pane), "step {step}");
                }
            }
            3 => {
                let by = random.below(3000) as f64;
                layout
                    .resize(pane, side, by, AREA)
                    .expect("a known pane or divider");
            }
            4 => {
                let dividers = layout.dividers(AREA);
                if !dividers.is_empty() {
                    let position = random.below(1400) as f64 - 100.0;
                    let divider = &dividers[random.below(dividers.len())];
                    layout
                        .drag_divider(divider.id, position, AREA)
                        .expect("a known pane or divider");
                    check_drag(&layout, &dividers, divider, position, step);
                }
                // One from an earlier state either is still there or changes nothing.
                if let Some(old) = old_divider.replace(dividers.first().copied()).flatten() {
                    let same = layout.dividers(AREA).into_iter().find(|d| d.id == old.id);
                    let unchanged = layout.clone();
                    let result = layout.drag_divider(old.id, 300.0, AREA);
                    assert_eq!(result.is_ok(), same.is_some(), "step {step}");
                    if result.is_err() {
                        assert_eq!(layout, unchanged, "step {step}");
                    }
                }
            }
            5 => layout.equalize(),
            6 => layout.toggle_zoom(pane).expect("a known pane or divider"),
            7 | 8 => {
                let (change, from, to) = if operation == 7 {
                    (history.undo(before), &mut model.past, &mut model.future)
                } else {
                    (history.redo(before), &mut model.future, &mut model.past)
                };
                let state = from.pop();
                assert_eq!(
                    change.as_ref().map(|s| &s.layout),
                    state.as_ref().map(|s| &s.0),
                    "step {step}"
                );
                if let Some(state) = state {
                    to.push(now);
                    (layout, expected) = state;
                }
            }
            9 => {
                let target = panes[random.below(panes.len())];
                let zone = [DropZone::Edge(side), DropZone::Centre][random.below(2)];
                layout.dock(pane, target, zone).expect("known panes");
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
    assert!(counts.iter().all(|n| *n > steps / 20), "{counts:?}");
}

#[test]
fn a_hundred_thousand_random_operations_lose_no_pane() {
    for seed in 1..=10 {
        println!("seed {seed}"); // shown when the test fails
        run(seed, 10_000);
    }
}
