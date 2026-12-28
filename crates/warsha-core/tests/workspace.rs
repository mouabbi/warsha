//! Saving what is open: the file, its older versions and the timing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use tempfile::TempDir;
use warsha_core::document::{Document, Loaded, Problem, SaveError, load, parse};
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
        ..Pane::default()
    };
    let workspace = Workspace {
        name: Some(name.into()),
        layout,
        focus: Some(two),
        panes: [(one, pane), (two, Pane::default())].into(),
        ..Workspace::default()
    };
    let window = Window {
        workspaces: vec![workspace],
        ..Window::default()
    };
    OpenWindows {
        windows: vec![window],
        ..OpenWindows::default()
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
    let Loaded {
        content, mut file, ..
    } = open(&path);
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
fn there_is_always_a_number_for_the_next_pane() {
    let file = |pane: u64| {
        read(&format!(
            r#"{{"version":1,"windows":[{{"workspaces":[{{"layout":{{"tree":[{{"pane":{pane}}}]}}}}]}}]}}"#
        ))
    };
    assert!(matches!(
        file(u64::MAX).problem,
        Some(Problem::Damaged { .. })
    ));
    assert!(file((1 << 53) + 1).problem.is_some());
    assert_eq!(file(7).content.next_pane(), PaneId(8));
    assert_eq!(
        file(1 << 53).content.next_pane(),
        PaneId(1),
        "the next file must be readable too"
    );
}

/// Not a test: the program that the next one stops. It saves layouts as fast as it can.
#[test]
#[ignore = "runs until it is killed"]
fn keeps_saving() {
    let Some(path) = std::env::var_os("KEEPS_SAVING") else {
        return;
    };
    let Loaded {
        content, mut file, ..
    } = open(Path::new(&path));
    let last = content.windows.first().map_or(0, |_| count_of(&content));
    for count in last + 1..=u32::MAX {
        let result = file.save_and_keep_older(&named(&count.to_string()));
        result.expect("it can be saved");
    }
}

fn count_of(open: &OpenWindows) -> u32 {
    name(open).parse().expect("a number")
}

#[test]
fn a_forced_stop_leaves_a_layout_that_was_saved() {
    let (_folder, path) = folder();
    let mut last = 0;
    for round in 0..100 {
        let mut program = Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "keeps_saving", "--ignored"])
            .env("KEEPS_SAVING", &path)
            .stdout(Stdio::null())
            .spawn()
            .expect("it starts");
        while !path.exists() {
            sleep(Duration::from_millis(1));
        }
        // At another moment each time.
        sleep(Duration::from_millis(30 + round * 7 % 60));
        program.kill().expect("it can be stopped");
        program.wait().expect("it ends");
        let loaded = open(&path);
        assert!(loaded.problem.is_none(), "{round}: {:?}", loaded.problem);
        let count = count_of(&loaded.content);
        assert_eq!(loaded.content, named(&count.to_string()));
        assert!(count >= last, "{count} after {last}");
        last = count;
    }
    assert!(last > 20, "it saved {last} times only");
}

#[test]
fn small_faults_are_corrected() {
    // A window whose terminals were all closed keeps its place.
    let place = r#"{"version":1,"windows":[{"place":{"left":7,"width":800,"height":600}},
        {"place":{"left":1e39,"width":800,"height":600}},{"place":{}}]}"#;
    let windows = read(place).content.windows;
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].place.as_ref().map(|p| p.left), Some(7.0));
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
fn an_endless_layout_does_not_end_the_app() {
    // Nested to one side, as deep as a file of some megabytes can say it.
    let mut tree = String::new();
    for n in 0..50_000 {
        tree += &format!(r#"{{"split":"vertical","ratio":0.5}},{{"pane":{n}}},"#);
    }
    let text = format!(
        r#"{{"version":1,"windows":[{{"workspaces":[{{"layout":{{"tree":[{tree}{{"pane":50000}}]}}}}]}}]}}"#
    );
    let Some(Problem::Damaged { reason, .. }) = read(&text).problem else {
        panic!("accepted")
    };
    assert!(reason.contains("too many panes"), "{reason}");
}

#[test]
fn what_a_later_version_adds_is_kept() {
    let text = r#"{"version":1,"a":1,"windows":[{"b":2,"workspaces":[{"c":3,
        "layout":{"tree":[{"pane":1}]},"panes":{"1":{"session":"x"}}}]}]}"#;
    let mut loaded = read(text);
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    let (_folder, path) = folder();
    loaded.file = open(&path).file;
    loaded.file.save_and_keep_older(&loaded.content).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let window = &json["windows"][0];
    let workspace = &window["workspaces"][0];
    assert_eq!(
        (&json["a"], &window["b"], &workspace["c"]),
        (&1.into(), &2.into(), &3.into())
    );
    assert_eq!(workspace["panes"]["1"]["session"], "x");
}

#[test]
fn changes_are_saved_together_and_soon() {
    let (_folder, path) = folder();
    let saver = Saver::new(open(&path).file, |error| panic!("{error}")).unwrap();
    for n in 0..5 {
        saver.save(named(&n.to_string()));
    }
    let start = Instant::now();
    while !path.exists() {
        // The limit is 1 s, and a busy test computer gets more time to write.
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "nothing was saved"
        );
        sleep(Duration::from_millis(5));
    }
    assert_eq!(name(&open(&path).content), "4");
    assert!(
        !path.with_file_name("open.json.older-1").exists(),
        "only the last was written"
    );

    saver.save(named("last"));
    drop(saver);
    assert_eq!(
        name(&open(&path).content),
        "last",
        "closing the app waits for the last change"
    );
}

#[test]
fn steady_changes_do_not_put_off_the_writing() {
    let (_folder, path) = folder();
    let saver = Saver::new(open(&path).file, |error| panic!("{error}")).unwrap();
    let start = Instant::now();
    while !path.exists() {
        saver.save(named("again"));
        sleep(Duration::from_millis(20));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "nothing was saved"
        );
    }
}

#[test]
fn a_change_after_an_error_does_not_wait_long() {
    let (_folder, path) = folder();
    let file = open(&path).file;
    let parent = path.parent().unwrap();
    fs::write(parent, "").unwrap();
    let saver = Saver::new(file, |_| {}).unwrap();
    saver.save(named("first"));
    // Tries at 0.4, 1.4 and 3.4 s, and the next one only at 7.4 s.
    sleep(Duration::from_millis(4500));
    fs::remove_file(parent).unwrap();
    let start = Instant::now();
    saver.save(named("second"));
    while !path.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "the change waited"
        );
        sleep(Duration::from_millis(5));
    }
    assert_eq!(name(&open(&path).content), "second");
}

/// Counts how often it is written.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Counted {
    #[serde(serialize_with = "count", default)]
    times: u8,
}

static TIMES: AtomicUsize = AtomicUsize::new(0);

fn count<S: serde::Serializer>(value: &u8, serializer: S) -> Result<S::Ok, S::Error> {
    TIMES.fetch_add(1, Ordering::Relaxed);
    serializer.serialize_u8(*value)
}

impl Document for Counted {
    const VERSION: u32 = 1;
}

#[test]
fn an_error_does_not_keep_the_computer_busy() {
    let (_folder, path) = folder();
    let file = load::<Counted>(&path).file;
    fs::write(path.parent().unwrap(), "").unwrap();
    let saver = Saver::new(file, |_| {}).unwrap();
    saver.save(Counted::default());
    sleep(Duration::from_secs(3));
    let times = TIMES.load(Ordering::Relaxed);
    assert!((1..=3).contains(&times), "{times} tries in 3 s");
}

#[test]
fn a_lasting_problem_with_older_versions_is_reported_once() {
    let (_folder, path) = folder();
    let (errors, reported) = mpsc::channel();
    fs::create_dir_all(path.with_file_name("open.json.older-new")).unwrap();
    let saver = Saver::new(open(&path).file, move |error| errors.send(error).unwrap()).unwrap();
    for n in 0..3 {
        saver.save(named(&n.to_string()));
        let start = Instant::now();
        while !path.exists() || name(&open(&path).content) != n.to_string() {
            assert!(start.elapsed() < Duration::from_secs(5), "it was not saved");
            sleep(Duration::from_millis(20));
        }
    }
    drop(saver);
    let all: Vec<_> = reported.iter().collect();
    assert!(
        matches!(all.as_slice(), [SaveError::OlderNotKept(_)]),
        "{all:?}"
    );
}

#[test]
fn an_error_is_reported_once_and_the_content_tried_again() {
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
    assert!(
        reported.recv_timeout(Duration::from_millis(1500)).is_err(),
        "but only once"
    );
    fs::remove_file(parent).unwrap();
    // Without another change, and without closing the app.
    let start = Instant::now();
    while !path.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "it was not tried again"
        );
        sleep(Duration::from_millis(20));
    }
    drop(saver);
    assert_eq!(name(&open(&path).content), "kept");
}

#[test]
fn closing_the_app_tries_a_last_time() {
    let (_folder, path) = folder();
    let (errors, reported) = mpsc::channel();
    let file = open(&path).file;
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

    /// A file with random mistakes is refused, or read as something that can be saved again.
    #[test]
    fn a_file_with_mistakes_is_harmless(changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6)) {
        let mut now = named("work");
        now.windows.push(named("more").windows.remove(0));
        let mut bytes = serde_json::to_vec(&now).unwrap();
        bytes.splice(1..1, *b"\"version\":1,");
        for (place, byte) in changes {
            let place = place.index(bytes.len());
            bytes[place] = byte;
        }
        if let Ok(read) = parse::<OpenWindows>(&bytes) {
            let mut again = serde_json::to_vec(&read).unwrap();
            again.splice(1..1, *b"\"version\":1,");
            prop_assert_eq!(parse::<OpenWindows>(&again), Ok(read));
        }
    }
}
