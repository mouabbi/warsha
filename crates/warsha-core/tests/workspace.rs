//! Saving what is open: the file, its older versions and the timing.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use tempfile::TempDir;
use warsha_core::document::{Loaded, Problem, load};
use warsha_core::layout::{Layout, PaneId, Rect, Side};
use warsha_core::saver::Saver;
use warsha_core::workspace::{OpenWindows, Pane, Window, Workspace};

const AREA: Rect = Rect {
    left: 0.0,
    top: 0.0,
    right: 1000.0,
    bottom: 700.0,
};

fn folder() -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("workspaces/open.json");
    (folder, path)
}

fn open(path: &Path) -> Loaded<OpenWindows> {
    load(path)
}

/// One window with one workspace, named to tell the versions apart.
fn named(name: &str) -> OpenWindows {
    let (one, two) = (PaneId(1), PaneId(2));
    let mut layout = Layout::new(one);
    layout.split(one, two, Side::Right).expect("a valid split");
    let pane = Pane {
        name: Some("été".into()),
        folder: Some(r"C:\Users\me".into()),
    };
    let workspace = Workspace {
        name: Some(name.into()),
        layout,
        focus: Some(two),
        panes: [(one, pane), (two, Pane::default())].into(),
    };
    OpenWindows {
        windows: vec![Window {
            workspaces: vec![workspace],
            active: 0,
        }],
    }
}

fn name(open: &OpenWindows) -> &str {
    open.windows[0].workspaces[0]
        .name
        .as_deref()
        .expect("a name")
}

fn read(text: &str) -> Loaded<OpenWindows> {
    let (_folder, path) = folder();
    fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    fs::write(&path, text).expect("a file");
    open(&path)
}

#[test]
fn what_is_open_comes_back() {
    let (_folder, path) = folder();
    let Loaded { content, file, .. } = open(&path);
    assert_eq!(content, OpenWindows::default());
    assert_eq!(content.next_pane(), PaneId(1));
    let mut now = named("work");
    now.windows[0].workspaces[0]
        .layout
        .toggle_zoom(PaneId(1))
        .unwrap();
    file.save_and_keep_older(&now).unwrap();
    let loaded = open(&path);
    assert!(loaded.problem.is_none());
    assert_eq!(loaded.content, now);
    assert_eq!(now.next_pane(), PaneId(3));
}

#[test]
fn three_older_versions_are_kept_and_used() {
    let (_folder, path) = folder();
    let file = open(&path).file;
    for n in 1..=5 {
        file.save_and_keep_older(&named(&n.to_string())).unwrap();
        // Saving again without a change must not push the older versions out.
        file.save_and_keep_older(&named(&n.to_string())).unwrap();
    }
    let mut files: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "open.json",
            "open.json.older-1",
            "open.json.older-2",
            "open.json.older-3"
        ]
    );
    assert_eq!(name(&open(&path).content), "5");

    // Each time the current file is damaged, the newest good version is used.
    let older = |n: u8| path.with_file_name(format!("open.json.older-{n}"));
    for (damaged, expected) in [(0, "4"), (1, "3"), (2, "2")] {
        if damaged > 0 {
            fs::write(older(damaged), "{").unwrap();
        }
        fs::write(&path, "{").unwrap();
        let loaded = open(&path);
        assert!(matches!(
            loaded.problem,
            Some(Problem::Damaged {
                recovered: true,
                ..
            })
        ));
        assert_eq!(name(&loaded.content), expected);
        // Also when the app stops before it saves anything.
        let again = open(&path);
        assert!(again.problem.is_none());
        assert_eq!(name(&again.content), expected);
    }
    fs::write(older(3), "{").unwrap();
    fs::write(&path, "{").unwrap();
    let loaded = open(&path);
    assert!(matches!(
        loaded.problem,
        Some(Problem::Damaged {
            recovered: false,
            ..
        })
    ));
    assert_eq!(loaded.content, OpenWindows::default());
}

#[test]
fn layouts_that_make_no_sense_are_refused() {
    let file = |tree: &str| {
        format!(r#"{{"version":1,"windows":[{{"workspaces":[{{"layout":{{"tree":{tree}}}}}]}}]}}"#)
    };
    assert!(read(&file(r#"[{"pane":1}]"#)).problem.is_none());
    for tree in [
        r#"[{"split":"horizontal","ratio":0.5},{"pane":1}]"#,
        r#"[{"pane":1},{"pane":2}]"#,
        r#"[{"split":"horizontal","ratio":0.5},{"pane":1},{"pane":1}]"#,
        r#"[{"split":"horizontal","ratio":0.0},{"pane":1},{"pane":2}]"#,
        r#"[{"split":"horizontal","ratio":1.5},{"pane":1},{"pane":2}]"#,
        r#"[{"split":"diagonal","ratio":0.5},{"pane":1},{"pane":2}]"#,
    ] {
        let loaded = read(&file(tree));
        assert!(
            matches!(loaded.problem, Some(Problem::Damaged { .. })),
            "{tree}"
        );
    }
    let twice = r#"{"version":1,"windows":[
        {"workspaces":[{"layout":{"tree":[{"pane":1}]}}]},
        {"workspaces":[{"layout":{"tree":[{"pane":1}]}}]}]}"#;
    let Some(Problem::Damaged { reason, .. }) = read(twice).problem else {
        panic!()
    };
    assert_eq!(reason, "pane 1 is in two workspaces");
}

#[test]
fn small_faults_are_corrected() {
    // An empty workspace before the shown one, unknown panes, and a zoom on a single pane.
    let loaded = read(
        r#"{"version":1,"windows":[
        {"active":1,"workspaces":[
            {"layout":{"tree":[]}},
            {"name":"shown","focus":9,"panes":{"9":{"name":"x"}},
             "layout":{"tree":[{"pane":4}],"zoomed":4}},
            {"name":"last","layout":{"tree":[{"pane":5}]}}]},
        {"active":7,"workspaces":[{"layout":{"tree":[{"pane":6}]}}]},
        {"workspaces":[]}]}"#,
    );
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    let windows = loaded.content.windows;
    assert_eq!(windows.len(), 2);
    assert_eq!((windows[0].active, windows[1].active), (0, 0));
    let shown = &windows[0].workspaces[0];
    assert_eq!(shown.name.as_deref(), Some("shown"));
    assert_eq!(shown.focus, Some(PaneId(4)));
    assert_eq!(shown.layout.zoomed(), None);
    assert_eq!(shown.panes, [(PaneId(4), Pane::default())].into());
}

#[test]
fn a_very_deep_layout_can_be_read_again() {
    let (_folder, path) = folder();
    let mut now = named("deep");
    let workspace = &mut now.windows[0].workspaces[0];
    for n in 3..500 {
        workspace
            .layout
            .split(PaneId(n - 1), PaneId(n), Side::Bottom)
            .unwrap();
        workspace.panes.insert(PaneId(n), Pane::default());
    }
    open(&path).file.save_and_keep_older(&now).unwrap();
    assert_eq!(open(&path).content, now);
}

#[test]
fn changes_are_saved_together_within_a_second() {
    let (_folder, path) = folder();
    let saver = Saver::new(open(&path).file, |error| panic!("{error}")).unwrap();
    let start = Instant::now();
    // Changes that never pause for long must not put the first writing off.
    let mut n = 0;
    while !path.exists() {
        saver.save(named(&n.to_string()));
        n += 1;
        sleep(Duration::from_millis(20));
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "nothing was saved after 1 s"
        );
    }
    assert!(
        n > 3,
        "changes that follow each other are written once, not {n}"
    );
    assert!(!path.with_file_name("open.json.older-1").exists());

    saver.save(named("last"));
    drop(saver);
    assert_eq!(
        name(&open(&path).content),
        "last",
        "closing the app waits for the last change"
    );
}

#[test]
fn an_error_is_reported_and_the_content_tried_again() {
    let (_folder, path) = folder();
    let (errors, reported) = mpsc::channel();
    let file = open(&path).file;
    // A file where the folder should be.
    let parent = path.parent().unwrap();
    fs::write(parent, "").unwrap();
    let saver = Saver::new(file, move |error| errors.send(error).unwrap()).unwrap();
    saver.save(named("kept"));
    reported
        .recv_timeout(Duration::from_secs(5))
        .expect("the error is reported");
    fs::remove_file(parent).unwrap();
    drop(saver);
    assert_eq!(name(&open(&path).content), "kept");
}

proptest! {
    /// Any layout made with the public functions is the same after saving and reading.
    #[test]
    fn layouts_survive_the_file(steps in prop::collection::vec((0usize..100, 0u8..4, 0u8..3, -600.0..600.0), 0..30)) {
        let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom];
        let mut layout = Layout::new(PaneId(0));
        for (n, (pane, side, action, by)) in steps.into_iter().enumerate() {
            let panes = layout.panes();
            let pane = panes[pane % panes.len()];
            let side = sides[usize::from(side)];
            match action {
                0 => layout.split(pane, PaneId(n as u64 + 1), side).unwrap(),
                1 => { layout.resize(pane, side, by, AREA).unwrap(); }
                _ => layout.toggle_zoom(pane).unwrap(),
            }
        }
        let json = serde_json::to_string(&layout).unwrap();
        prop_assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);
    }
}
