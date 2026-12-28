use proptest::prelude::*;
use warsha_core::layout::{DropZone, Layout, PaneId, Rect, Side};
use warsha_core::spaces::{Closed, Spaces, sidebar_width};
use warsha_core::workspace::{Pane, Window, Workspace};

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

/// Workspace 1 with panes 1 and 2 side by side, and workspace 2 with pane 3, which is shown.
fn two_workspaces() -> Spaces {
    let mut spaces = Spaces::new();
    let second = spaces.split(PaneId(1), Side::Right, area());
    assert_eq!((second, spaces.add()), (Some(PaneId(2)), PaneId(3)));
    spaces
}

fn panes(spaces: &Spaces) -> Vec<(u64, Vec<u64>)> {
    let list = spaces.list().iter();
    list.map(|space| {
        let panes = space.layout.panes().into_iter().map(|pane| pane.0);
        (space.number, panes.collect())
    })
    .collect()
}

#[test]
fn a_terminal_moves_within_its_workspace() {
    let mut spaces = two_workspaces();
    let left = DropZone::Edge(Side::Left);
    assert!(spaces.dock(PaneId(2), PaneId(1), left, area()));
    assert_eq!(panes(&spaces), [(1, vec![2, 1]), (2, vec![3])]);
    assert_eq!(spaces.active(), Some(PaneId(2)), "it is shown too");
    assert!(spaces.dock(PaneId(2), PaneId(1), DropZone::Centre, area()));
    assert_eq!(panes(&spaces), [(1, vec![1, 2]), (2, vec![3])]);
    assert!(!spaces.dock(PaneId(1), PaneId(1), left, area()));
    assert!(!spaces.dock(PaneId(9), PaneId(1), left, area()));
}

#[test]
fn a_terminal_moves_to_another_workspace() {
    let mut spaces = two_workspaces();
    let bottom = DropZone::Edge(Side::Bottom);
    assert!(spaces.dock(PaneId(1), PaneId(3), bottom, area()));
    assert_eq!(panes(&spaces), [(1, vec![2]), (2, vec![3, 1])]);
    // The two change places.
    assert!(spaces.dock(PaneId(2), PaneId(3), DropZone::Centre, area()));
    assert_eq!(panes(&spaces), [(1, vec![3]), (2, vec![2, 1])]);
    assert_eq!(spaces.active(), Some(PaneId(2)));
    // A workspace goes with its last terminal.
    assert!(spaces.move_to(PaneId(3), 2, area()));
    assert_eq!(panes(&spaces), [(2, vec![2, 3, 1])]);
    assert!(!spaces.move_to(PaneId(3), 2, area()), "it is there already");
    assert!(!spaces.move_to(PaneId(3), 1, area()), "it is gone");
    assert!(spaces.move_to_new(PaneId(3)));
    assert_eq!(panes(&spaces), [(2, vec![2, 1]), (3, vec![3])]);
    assert!(!spaces.move_to_new(PaneId(3)), "it is alone already");
}

#[test]
fn a_move_without_room_changes_nothing() {
    let mut spaces = two_workspaces();
    let before = panes(&spaces);
    let narrow = Rect::new(200.0, 800.0);
    let right = DropZone::Edge(Side::Right);
    assert!(!spaces.dock(PaneId(1), PaneId(3), right, narrow));
    assert_eq!((panes(&spaces), spaces.active()), (before, Some(PaneId(3))));
    // Below it, there is room.
    assert!(spaces.move_to(PaneId(1), 2, narrow));
    let tiny = Rect::new(200.0, 200.0);
    assert!(!spaces.move_to(PaneId(2), 2, tiny));
}

#[test]
fn the_sidebar_keeps_a_width_that_can_be_read() {
    assert_eq!(sidebar_width(228.0, 1400.0), 228.0);
    assert_eq!(sidebar_width(900.0, 1000.0), 280.0);
    assert_eq!(sidebar_width(10.0, 1000.0), 170.0);
    assert_eq!(sidebar_width(228.0, 480.0), 170.0);
}

#[test]
fn what_was_open_comes_back() {
    let mut spaces = two_workspaces();
    assert_eq!(spaces.close(PaneId(3)), Closed::Focus(PaneId(2)));
    let third = spaces.add();
    spaces.focus(PaneId(1));
    let mut window = Window::default();
    let known = |pane: PaneId| {
        (pane == PaneId(2)).then(|| Pane {
            folder: Some(r"D:\work".into()),
            shell: Some("Git Bash".into()),
            ..Pane::default()
        })
    };
    assert!(spaces.keep_in(&mut window, known));
    assert!(!spaces.keep_in(&mut window, known), "nothing changed");
    assert!(
        !spaces.keep_in(&mut window, |_| None),
        "the last folder stays"
    );
    let shell = window.workspaces[0].panes[&PaneId(2)].shell.as_deref();
    assert_eq!(shell, Some("Git Bash"));
    assert_eq!(
        window.workspaces[0].panes[&PaneId(2)].folder.as_deref(),
        Some(r"D:\work")
    );
    let mut again = Spaces::open(&window, PaneId(5));
    assert_eq!(panes(&again), [(1, vec![1, 2]), (3, vec![4])]);
    assert_eq!((again.active(), third), (Some(PaneId(1)), PaneId(4)));
    // New ones get numbers that nobody had.
    assert_eq!(again.add(), PaneId(5));
    assert_eq!(panes(&again)[2], (4, vec![5]));
}

#[test]
fn values_of_a_later_version_stay_with_their_pane() {
    let mut spaces = two_workspaces();
    let mut window = Window::default();
    spaces.keep_in(&mut window, |_| None);
    window.workspaces[0]
        .other
        .insert("color".into(), "red".into());
    let pane = window.workspaces[1].panes.get_mut(&PaneId(3)).unwrap();
    pane.other.insert("session".into(), "x".into());
    assert!(spaces.dock(PaneId(3), PaneId(1), DropZone::Edge(Side::Top), area()));
    assert!(spaces.keep_in(&mut window, |_| None));
    assert_eq!(window.workspaces.len(), 1);
    assert_eq!(window.workspaces[0].other["color"], "red");
    assert_eq!(window.workspaces[0].panes[&PaneId(3)].other["session"], "x");
}

#[test]
fn names_stay_until_they_are_empty() {
    let mut spaces = two_workspaces();
    let title = |spaces: &Spaces| spaces.list()[1].title();
    assert_eq!(title(&spaces), "Workspace 2");
    spaces.rename(2, "  web \u{202e}site\n ");
    spaces.rename(9, "nobody");
    assert_eq!(title(&spaces), "web site");
    let mut window = Window::default();
    assert!(spaces.keep_in(&mut window, |_| None));
    let mut again = Spaces::open(&window, PaneId(4));
    assert_eq!(title(&again), "web site");
    again.rename(2, " \u{200b}");
    assert_eq!(title(&again), "Workspace 2");
    assert!(again.keep_in(&mut window, |_| None));
    assert_eq!(window.workspaces[1].name, None);
    // The usual name is none, so it is not saved.
    again.rename(2, "Workspace 2");
    assert_eq!(again.list()[1].name, None);
    again.rename(2, &"é".repeat(500));
    assert_eq!(title(&again).chars().count(), 80);
}

#[test]
fn strange_files_give_a_window_that_works() {
    let space = |number, pane| Workspace {
        number,
        layout: Layout::new(PaneId(pane)),
        ..Workspace::default()
    };
    let window = Window {
        workspaces: vec![
            space(Some(2), 1),
            space(Some(2), 2),
            space(None, 3),
            space(Some(u64::MAX), 4),
            Workspace::default(),
        ],
        active: 9,
        ..Window::default()
    };
    let spaces = Spaces::open(&window, PaneId(7));
    let expected = [(2, vec![1]), (3, vec![2]), (4, vec![3]), (5, vec![4])];
    assert_eq!(panes(&spaces), expected);
    assert_eq!(spaces.active(), Some(PaneId(4)));
    let empty = Spaces::open(&Window::default(), PaneId(7));
    assert_eq!(panes(&empty), [(1, vec![7])]);
}

proptest! {
    #[test]
    fn the_pane_with_the_focus_can_always_be_seen(
        steps in proptest::collection::vec((0..10u8, any::<prop::sample::Index>(), any::<prop::sample::Index>()), 1..60)
    ) {
        let mut spaces = Spaces::new();
        let mut open = vec![PaneId(1)];
        for (step, index, other) in steps {
            let pane = open[index.index(open.len())];
            let target = open[other.index(open.len())];
            let before = spaces.active();
            match step {
                0 => open.push(spaces.add()),
                1 => open.extend(spaces.split(pane, Side::Right, area())),
                2 => open.extend(spaces.split(pane, Side::Bottom, area())),
                3 => spaces.zoom(pane),
                4 => prop_assert!(spaces.focus(pane)),
                5..=8 => {
                    let moved = match step {
                        5 => spaces.dock(pane, target, DropZone::Centre, area()),
                        6 => spaces.dock(pane, target, DropZone::Edge(Side::Top), area()),
                        7 => spaces.move_to(pane, other.index(9) as u64, area()),
                        _ => spaces.move_to_new(pane),
                    };
                    prop_assert_eq!(spaces.active(), if moved { Some(pane) } else { before });
                }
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
            let mut window = Window::default();
            spaces.keep_in(&mut window, |_| None);
            let next = PaneId(open.last().map_or(1, |pane| pane.0 + 1));
            if !open.is_empty() {
                let again = Spaces::open(&window, next);
                prop_assert_eq!(again.list(), spaces.list());
                prop_assert_eq!(again.active(), spaces.active());
            }
            for space in spaces.list() {
                let visible = space.layout.visible(area());
                prop_assert!(visible.iter().any(|(pane, _)| *pane == space.active));
            }
            let Some(shown) = spaces.shown() else {
                prop_assert!(open.is_empty());
                return Ok(());
            };
            let visible = shown.layout.visible(area());
            prop_assert!(visible.iter().any(|(pane, _)| *pane == shown.active));
        }
    }
}

#[test]
fn a_collapsed_workspace_stays_collapsed() {
    let mut spaces = two_workspaces();
    spaces.collapse(2);
    spaces.collapse(9);
    let mut window = Window::default();
    assert!(spaces.keep_in(&mut window, |_| None));
    let mut again = Spaces::open(&window, PaneId(9));
    let collapsed: Vec<_> = again.list().iter().map(|space| space.collapsed).collect();
    assert_eq!(collapsed, [false, true]);
    again.collapse(2);
    assert!(again.keep_in(&mut window, |_| None));
    assert!(!window.workspaces[1].collapsed);
}
