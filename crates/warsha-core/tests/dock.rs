//! Docking, with the cases of Govi's `test_layout.swift` (MIT License; see NOTICE).

use warsha_core::layout::{DropZone, Layout, LayoutError, PaneId, Rect, Side};

const AREA: Rect = Rect {
    left: 0.0,
    top: 0.0,
    right: 1000.0,
    bottom: 800.0,
};
const ZONES: [DropZone; 5] = [
    DropZone::Edge(Side::Left),
    DropZone::Edge(Side::Right),
    DropZone::Edge(Side::Top),
    DropZone::Edge(Side::Bottom),
    DropZone::Centre,
];
const UNKNOWN: PaneId = PaneId(99);

fn panes() -> impl Iterator<Item = PaneId> {
    (0..8).map(PaneId)
}

/// Eight panes, each cut from the one with half its number.
fn eight() -> Layout {
    let mut layout = Layout::new(PaneId(0));
    for i in 1..8 {
        let side = if i % 2 == 0 {
            Side::Bottom
        } else {
            Side::Right
        };
        layout
            .split(PaneId((i - 1) / 2), PaneId(i), side)
            .expect("a valid split");
    }
    layout
}

fn area(layout: &Layout, pane: PaneId) -> Rect {
    layout
        .areas(AREA)
        .into_iter()
        .find(|(p, _)| *p == pane)
        .expect("the pane is there")
        .1
}

fn sorted(layout: &Layout) -> Vec<PaneId> {
    let mut panes = layout.panes();
    panes.sort();
    panes
}

#[test]
fn repeated_moves_keep_every_pane() {
    let mut layout = eight();
    for source in panes() {
        for target in panes() {
            for zone in ZONES {
                let before = layout.clone();
                layout.dock(source, target, zone).unwrap();
                assert_eq!(sorted(&layout), panes().collect::<Vec<_>>());
                if zone == DropZone::Centre {
                    let mut back = layout.clone();
                    back.dock(source, target, zone).unwrap();
                    assert_eq!(back, before);
                }
            }
        }
    }
}

#[test]
fn a_drop_only_changes_the_panes_that_take_part() {
    let start = eight();
    for source in panes() {
        for target in panes() {
            for zone in ZONES {
                let mut docked = start.clone();
                docked.toggle_zoom(source).unwrap();
                let zoomed = docked.clone();
                docked.dock(source, target, zone).unwrap();
                if source == target {
                    assert_eq!(docked, zoomed);
                    continue;
                }
                assert_eq!(docked.zoomed(), None);
                let mut rest = start.clone();
                if zone == DropZone::Centre {
                    assert_eq!(area(&docked, source), area(&start, target));
                    assert_eq!(area(&docked, target), area(&start, source));
                } else {
                    rest.close(source).unwrap();
                    assert_eq!(area(&docked, source), zone.preview(area(&rest, target)));
                }
                for other in panes().filter(|p| *p != source && *p != target) {
                    assert_eq!(area(&docked, other), area(&rest, other));
                }
            }
        }
    }
}

#[test]
fn a_pane_from_another_workspace_can_be_dropped_on_an_edge() {
    let start = eight();
    for target in panes() {
        for zone in &ZONES[..4] {
            let mut docked = start.clone();
            docked.dock(UNKNOWN, target, *zone).unwrap();
            assert_eq!(docked.panes().len(), 9);
            assert_eq!(area(&docked, UNKNOWN), zone.preview(area(&start, target)));
            for other in panes().filter(|p| *p != target) {
                assert_eq!(area(&docked, other), area(&start, other));
            }
        }
    }
}

#[test]
fn panes_of_two_workspaces_can_change_places() {
    let (mut here, start) = (eight(), eight());
    here.replace(PaneId(3), UNKNOWN).unwrap();
    assert_eq!(area(&here, UNKNOWN), area(&start, PaneId(3)));
    assert!(!here.contains(PaneId(3)));
    assert_eq!(
        here.replace(PaneId(3), PaneId(50)),
        Err(LayoutError::UnknownPane(PaneId(3)))
    );
    assert_eq!(
        here.replace(PaneId(1), PaneId(2)),
        Err(LayoutError::DuplicatePane(PaneId(2)))
    );
}

#[test]
fn wrong_drops_change_nothing() {
    let mut layout = eight();
    let left = DropZone::Edge(Side::Left);
    assert_eq!(
        layout.dock(PaneId(0), UNKNOWN, left),
        Err(LayoutError::UnknownPane(UNKNOWN))
    );
    let centre = DropZone::Centre;
    assert_eq!(
        layout.dock(UNKNOWN, PaneId(0), centre),
        Err(LayoutError::UnknownPane(UNKNOWN))
    );
    assert_eq!(layout, eight());
}

#[test]
fn docking_splits_the_pane_and_not_the_workspace() {
    // A | (B / C / D). Dropping C at the right of A gives (A | C) | (B / D).
    let [a, b, c, d] = [0, 1, 2, 3].map(PaneId);
    let mut layout = Layout::new(a);
    layout.split(a, b, Side::Right).unwrap();
    layout.split(b, c, Side::Bottom).unwrap();
    layout.split(c, d, Side::Bottom).unwrap();
    layout.dock(c, a, DropZone::Edge(Side::Right)).unwrap();
    let rect = |left, top, right, bottom| Rect {
        left,
        top,
        right,
        bottom,
    };
    assert_eq!(area(&layout, a), rect(0.0, 0.0, 250.0, 800.0));
    assert_eq!(area(&layout, c), rect(250.0, 0.0, 500.0, 800.0));
    assert_eq!(area(&layout, b), rect(500.0, 0.0, 1000.0, 400.0));
    assert_eq!(area(&layout, d), rect(500.0, 400.0, 1000.0, 800.0));
}

#[test]
fn the_zone_is_the_nearest_edge_within_a_quarter() {
    use DropZone::{Centre, Edge};
    use Side::{Bottom, Left, Right, Top};
    for (x, y, zone) in [
        (10.0, 80.0, Edge(Left)),
        (990.0, 80.0, Edge(Right)),
        (200.0, 10.0, Edge(Top)),
        (200.0, 790.0, Edge(Bottom)),
        (10.0, 400.0, Edge(Left)),
        (990.0, 400.0, Edge(Right)),
        (500.0, 10.0, Edge(Top)),
        (500.0, 790.0, Edge(Bottom)),
        (500.0, 400.0, Centre),
        (249.0, 400.0, Edge(Left)),
        (250.0, 400.0, Centre),
        (750.0, 400.0, Centre),
        (751.0, 400.0, Edge(Right)),
        (500.0, 200.0, Centre),
        (500.0, 601.0, Edge(Bottom)),
        (-500.0, 400.0, Edge(Left)),
        (f64::NAN, 400.0, Centre),
    ] {
        assert_eq!(DropZone::at(x, y, AREA), zone, "{x} {y}");
        // The place of the pane in the window does not matter.
        let moved = Rect {
            left: 300.0,
            top: 100.0,
            right: 1300.0,
            bottom: 900.0,
        };
        assert_eq!(DropZone::at(x + 300.0, y + 100.0, moved), zone, "{x} {y}");
    }
    assert_eq!(DropZone::at(0.0, 0.0, Rect::new(0.0, 0.0)), Centre);
    assert_eq!(DropZone::at(5.0, 5.0, Rect::new(0.0, 0.0)), Centre);
    assert_eq!(DropZone::at(f64::INFINITY, 5.0, AREA), Centre);
    assert_eq!(DropZone::at(5.0, f64::NAN, AREA), Centre);
}

#[test]
fn replacing_a_pane_keeps_the_zoom_on_its_place() {
    let mut l = Layout::new(PaneId(1));
    l.split(PaneId(1), PaneId(2), Side::Right).unwrap();
    l.toggle_zoom(PaneId(1)).unwrap();
    l.replace(PaneId(1), PaneId(3)).unwrap();
    assert_eq!(l.zoomed(), Some(PaneId(3)));
    l.replace(PaneId(2), PaneId(4)).unwrap();
    assert_eq!(l.zoomed(), Some(PaneId(3)));
}
