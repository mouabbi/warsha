//! The settings file: what a user, a crash or another version of the app can do to it.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;
use warsha_core::document::{Document, Loaded, Problem, SaveError, load};
use warsha_core::settings::{CursorShape, Settings};
use warsha_core::theme::ChromeMode;

struct Folder(TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("a temporary folder"))
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("Warsha/settings.json")
    }

    /// Writes the file as something else than the app would.
    fn with(content: impl AsRef<[u8]>) -> Self {
        let folder = Self::new();
        fs::create_dir_all(folder.path().parent().expect("a parent")).expect("a folder");
        fs::write(folder.path(), content).expect("a file");
        folder
    }

    fn load(&self) -> Loaded<Settings> {
        load(self.path())
    }

    fn files(&self) -> Vec<String> {
        let folder = fs::read_dir(self.0.path().join("Warsha")).expect("the folder");
        let mut names: Vec<_> = folder
            .map(|f| {
                f.expect("a file")
                    .file_name()
                    .into_string()
                    .expect("a name")
            })
            .collect();
        names.retain(|name| !name.ends_with(".lock"));
        names.sort();
        names
    }
}

#[test]
fn a_first_start_uses_the_defaults() {
    let folder = Folder::new();
    let loaded = folder.load();
    assert!(loaded.problem.is_none() && !loaded.file.is_read_only());
    assert_eq!(loaded.content, Settings::default());
    let Settings {
        appearance,
        terminal,
        ..
    } = loaded.content;
    assert_eq!(
        (appearance.theme.as_str(), appearance.interface),
        ("graphite", ChromeMode::Follow)
    );
    assert_eq!(
        (terminal.font.as_str(), terminal.font_size),
        ("JetBrains Mono", 14)
    );
    assert_eq!((terminal.line_height, terminal.padding), (8, 14));
    assert_eq!(
        (terminal.cursor, terminal.cursor_blinks),
        (CursorShape::Bar, false)
    );
    assert!(!terminal.ligatures && !terminal.thicker_text);
    assert!(!folder.path().exists(), "reading writes nothing");
}

#[test]
fn saved_settings_come_back() {
    let folder = Folder::new();
    let Loaded {
        mut content,
        mut file,
        ..
    } = folder.load();
    content.appearance.theme = "nord".into();
    content.appearance.interface = ChromeMode::Dark;
    content.terminal.font = "Été ورشة".into();
    content.terminal.cursor = CursorShape::Underline;
    file.save(&content).unwrap();
    content.terminal.font_size = 20;
    file.save(&content).unwrap();
    assert_eq!(folder.load().content, content);
    assert_eq!(folder.files(), ["settings.json"], "no temporary file stays");
    let json: Value = serde_json::from_slice(&fs::read(folder.path()).unwrap()).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["terminal"]["cursor"], "underline");
}

#[test]
fn a_damaged_file_is_kept_and_the_app_starts() {
    let cut = r#"{"version":1,"terminal":{"font_si"#;
    let wrong_type = r#"{"version":1,"terminal":{"font_size":"big"}}"#;
    for damaged in [
        "",
        "\0\0\0\0",
        cut,
        wrong_type,
        "[]",
        "{}",
        r#"{"version":-1}"#,
    ] {
        let folder = Folder::with(damaged);
        // The app may stop before it saves, and start again.
        for _ in 0..2 {
            let loaded = folder.load();
            assert_eq!(loaded.content, Settings::default());
            let Some(Problem::Damaged {
                copy,
                reason,
                recovered: false,
            }) = loaded.problem
            else {
                panic!("{damaged}: {:?}", loaded.problem);
            };
            assert!(!reason.is_empty());
            assert_eq!(fs::read_to_string(&copy).unwrap(), damaged);
            assert_eq!(folder.files(), ["settings.json", "settings.json.damaged-1"]);
        }
        let mut loaded = folder.load();
        loaded.file.save(&loaded.content).unwrap();
        assert!(folder.load().problem.is_none());

        // A second accident does not replace the first copy.
        fs::write(folder.path(), "again").unwrap();
        folder.load();
        let copy = |n: u8| {
            folder
                .path()
                .with_file_name(format!("settings.json.damaged-{n}"))
        };
        assert_eq!(fs::read_to_string(copy(1)).unwrap(), damaged);
        assert_eq!(fs::read_to_string(copy(2)).unwrap(), "again");
    }
}

#[test]
fn changes_from_outside_are_not_lost() {
    let folder = Folder::new();
    let Loaded {
        content, mut file, ..
    } = folder.load();
    file.save(&content).unwrap();
    let edited = r#"{"version":1,"appearance":{"theme":"nord"}}"#;
    fs::write(folder.path(), edited).unwrap();
    assert!(matches!(file.save(&content), Err(SaveError::Changed)));
    assert_eq!(fs::read_to_string(folder.path()).unwrap(), edited);
    // The app loads it again, and can save then.
    let mut loaded = folder.load();
    assert_eq!(loaded.content.appearance.theme, "nord");
    loaded.content.terminal.font_size = 20;
    loaded.file.save(&loaded.content).unwrap();

    // A newer version of the app ran meanwhile. Its file stays, also for the other way to save.
    let newer = r#"{"version":2}"#;
    for keep_older in [false, true] {
        let mut loaded = folder.load();
        fs::write(folder.path(), newer).unwrap();
        for _ in 0..2 {
            let result = if keep_older {
                loaded.file.save_and_keep_older(&loaded.content)
            } else {
                loaded.file.save(&loaded.content)
            };
            assert!(matches!(result, Err(SaveError::NotReplaced)), "{result:?}");
        }
        assert_eq!(fs::read_to_string(folder.path()).unwrap(), newer);
        fs::write(folder.path(), edited).unwrap();
    }
    assert_eq!(folder.files(), ["settings.json"]);
}

#[test]
fn a_newer_file_is_not_touched() {
    let newer = r#"{"version":2,"terminal":"something else"}"#;
    let folder = Folder::with(newer);
    let mut loaded = folder.load();
    assert!(matches!(
        loaded.problem,
        Some(Problem::Newer { version: 2 })
    ));
    assert!(loaded.file.is_read_only());
    assert!(loaded.file.save(&loaded.content).is_err());
    assert_eq!(fs::read_to_string(folder.path()).unwrap(), newer);
    assert_eq!(folder.files(), ["settings.json"]);
}

#[test]
fn a_file_that_cannot_be_read_is_not_replaced() {
    let folder = Folder::new();
    fs::create_dir_all(folder.path()).unwrap();
    let mut loaded = folder.load();
    assert!(matches!(loaded.problem, Some(Problem::Unreadable(_))));
    assert!(loaded.file.save(&loaded.content).is_err());
    assert!(folder.path().is_dir());
}

#[test]
fn a_file_written_by_hand_is_welcome() {
    // With the mark of old Windows editors, values out of range and unknown ones.
    let text = "\u{feff}{\"version\": 1, \"future\": {\"a\": [1]},
        \"terminal\": {\"font_size\": 200, \"padding\": 99, \"line_height\": 90, \"sound\": true}}";
    let folder = Folder::with(text);
    let mut loaded = folder.load();
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    let terminal = &loaded.content.terminal;
    assert_eq!(
        (terminal.font_size, terminal.padding, terminal.line_height),
        (28, 32, 40)
    );
    assert_eq!(terminal.font, "JetBrains Mono");

    loaded.file.save(&loaded.content).unwrap();
    let json: Value = serde_json::from_slice(&fs::read(folder.path()).unwrap()).unwrap();
    assert_eq!(json["future"], json!({"a": [1]}));
    assert_eq!(json["terminal"]["sound"], true);
}

#[test]
fn a_crash_while_saving_leaves_the_old_file() {
    let folder = Folder::with(r#"{"version":1,"appearance":{"theme":"ember"}}"#);
    // What is on the disk when the app stops before the last step.
    fs::write(
        folder.path().with_file_name("settings.json.new"),
        r#"{"version":1,"app"#,
    )
    .unwrap();
    let mut loaded = folder.load();
    assert_eq!(loaded.content.appearance.theme, "ember");
    loaded.file.save(&loaded.content).unwrap();
    assert_eq!(folder.files(), ["settings.json"]);
}

/// A document in its third version, to try the way through older ones.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Third {
    names: Vec<String>,
}

impl Document for Third {
    const VERSION: u32 = 3;

    fn migrate(from: u32, mut content: Value) -> Value {
        match from {
            // Version 1 had one "title", which version 2 called "name".
            1 => json!({ "name": content["title"].take() }),
            2 => json!({ "names": [content["name"].take()] }),
            _ => content,
        }
    }
}

#[test]
fn older_versions_are_migrated_step_by_step() {
    for old in [
        r#"{"version":1,"title":"a"}"#,
        r#"{"version":2,"name":"a"}"#,
        r#"{"version":3,"names":["a"]}"#,
    ] {
        let folder = Folder::with(old);
        let mut loaded: Loaded<Third> = load(folder.path());
        assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
        assert_eq!(
            loaded.content,
            Third {
                names: vec!["a".into()]
            }
        );
        assert_eq!(
            fs::read_to_string(folder.path()).unwrap(),
            old,
            "only saving writes"
        );
        loaded.file.save(&loaded.content).unwrap();
        assert!(
            fs::read_to_string(folder.path())
                .unwrap()
                .contains(r#""version": 3"#)
        );
    }
}

#[test]
fn a_number_out_of_range_costs_no_other_setting() {
    for (written, size) in [
        ("300", 28),
        ("-1", 10),
        ("14.6", 15),
        ("1e99", 28),
        ("12", 12),
    ] {
        let text = format!(
            r#"{{"version":1,"appearance":{{"theme":"nord"}},"terminal":{{"font_size":{written}}}}}"#
        );
        let loaded = Folder::with(text).load();
        assert!(loaded.problem.is_none(), "{written}: {:?}", loaded.problem);
        assert_eq!(loaded.content.terminal.font_size, size, "{written}");
        assert_eq!(loaded.content.appearance.theme, "nord");
    }
}

/// Settings told apart by their theme.
fn themed(theme: &str) -> Settings {
    let mut settings = Settings::default();
    settings.appearance.theme = theme.into();
    settings
}

fn themes(folder: &Folder) -> Vec<String> {
    let theme = |name: &String| {
        let json: Value =
            serde_json::from_slice(&fs::read(folder.path().with_file_name(name)).expect("a file"))
                .expect("JSON");
        json["appearance"]["theme"]
            .as_str()
            .expect("a theme")
            .to_owned()
    };
    folder.files().iter().map(theme).collect()
}

#[test]
fn three_older_versions_are_kept_and_used() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    for n in 1..=5 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
        // Saving again without a change must not push the older versions out.
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    let names = [
        "settings.json",
        "settings.json.older-1",
        "settings.json.older-2",
    ];
    assert_eq!(folder.files()[..3], names);
    assert_eq!(themes(&folder), ["5", "4", "3", "2"]);

    let older = |n: u8| {
        folder
            .path()
            .with_file_name(format!("settings.json.older-{n}"))
    };
    for (damaged, expected) in [(0, "4"), (1, "3"), (2, "2")] {
        if damaged > 0 {
            fs::write(older(damaged), "{").unwrap();
        }
        // The file is damaged, and then gone. The app may start twice before it saves.
        fs::write(folder.path(), "{").unwrap();
        for _ in 0..2 {
            let loaded = folder.load();
            assert!(matches!(
                loaded.problem,
                Some(Problem::Damaged {
                    recovered: true,
                    ..
                })
            ));
            assert_eq!(loaded.content, themed(expected));
        }
        fs::remove_file(folder.path()).unwrap();
        let loaded = folder.load();
        assert!(matches!(loaded.problem, Some(Problem::Missing)));
        assert_eq!(loaded.content, themed(expected));
    }
}

#[test]
fn a_damaged_file_does_not_become_an_older_version() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    file.save_and_keep_older(&themed("1")).unwrap();
    file.save_and_keep_older(&themed("2")).unwrap();
    fs::write(folder.path(), "{").unwrap();
    let mut loaded = folder.load();
    loaded.file.save_and_keep_older(&themed("3")).unwrap();
    fs::remove_file(folder.path().with_file_name("settings.json.damaged-1")).unwrap();
    assert_eq!(themes(&folder), ["3", "1"]);
}

#[test]
fn failed_saves_do_not_push_older_versions_out() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    for n in 1..=4 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    // Stands for a full disk.
    let new = folder.path().with_file_name("settings.json.new");
    fs::create_dir(&new).unwrap();
    for _ in 0..3 {
        assert!(matches!(
            file.save_and_keep_older(&themed("5")),
            Err(SaveError::Io(_))
        ));
    }
    fs::remove_dir(&new).unwrap();
    assert_eq!(themes(&folder), ["4", "3", "2", "1"]);
}

#[test]
fn a_problem_with_an_older_version_does_not_stop_saving() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    for n in 1..=4 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    let oldest = folder.path().with_file_name("settings.json.older-3");
    fs::remove_file(&oldest).unwrap();
    fs::create_dir_all(oldest.join("in the way")).unwrap();
    let result = file.save_and_keep_older(&themed("5"));
    assert!(
        matches!(result, Err(SaveError::OlderNotKept(_))),
        "{result:?}"
    );
    fs::remove_dir_all(&oldest).unwrap();
    assert_eq!(
        themes(&folder),
        ["5", "3", "2"],
        "nothing that was kept is lost"
    );
}

#[test]
fn two_running_copies_do_not_disturb_each_other() {
    let folder = Folder::new();
    let save = |name: &str| {
        let mut file = folder.load().file;
        for n in 0..40 {
            // A busy test computer can take longer than the app waits.
            let content = themed(&format!("{name}{n}"));
            while let Err(error) = file.save_and_keep_older(&content) {
                assert!(
                    matches!(&error, SaveError::Io(e) if e.kind() == ErrorKind::WouldBlock),
                    "{error}"
                );
            }
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| save("a"));
        scope.spawn(|| save("b"));
    });
    let last = folder.load();
    assert!(last.problem.is_none());
    assert!(["a39", "b39"].contains(&last.content.appearance.theme.as_str()));
    let older = folder
        .files()
        .iter()
        .filter(|name| name.contains("older"))
        .count();
    assert_eq!(older, 3);
}

#[test]
fn a_full_disk_does_not_ruin_older_versions() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    for n in 1..=4 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    // Stands for a disk with room for the new file, and none for the copy.
    let copy = folder.path().with_file_name("settings.json.older-new");
    fs::create_dir(&copy).unwrap();
    for n in 5..=7 {
        let result = file.save_and_keep_older(&themed(&n.to_string()));
        assert!(
            matches!(result, Err(SaveError::OlderNotKept(_))),
            "{result:?}"
        );
    }
    fs::remove_dir(&copy).unwrap();
    assert_eq!(themes(&folder), ["7", "3", "2", "1"]);
}

#[test]
fn older_versions_that_cannot_be_read_are_no_first_start() {
    let folder = Folder::new();
    let older = folder.path().with_file_name("settings.json.older-1");
    fs::create_dir_all(&older).unwrap();
    let mut loaded = folder.load();
    assert!(matches!(loaded.problem, Some(Problem::Unreadable(_))));
    assert!(loaded.file.save_and_keep_older(&loaded.content).is_err());
    // A good one is enough.
    fs::write(
        folder.path().with_file_name("settings.json.older-2"),
        r#"{"version":1}"#,
    )
    .unwrap();
    assert!(matches!(folder.load().problem, Some(Problem::Missing)));
}

#[test]
fn older_versions_of_a_newer_app_are_not_pushed_out() {
    let folder = Folder::new();
    let older = |n: u8| {
        folder
            .path()
            .with_file_name(format!("settings.json.older-{n}"))
    };
    fs::create_dir_all(older(1).parent().unwrap()).unwrap();
    fs::write(older(1), r#"{"version":99}"#).unwrap();
    fs::write(older(2), r#"{"version":1}"#).unwrap();
    let mut loaded = folder.load();
    assert!(matches!(
        loaded.problem,
        Some(Problem::Newer { version: 99 })
    ));
    let result = loaded.file.save_and_keep_older(&loaded.content);
    assert!(matches!(result, Err(SaveError::NotReplaced)));
}

#[test]
fn a_damaged_file_without_a_copy_is_not_replaced() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    file.save_and_keep_older(&themed("1")).unwrap();
    file.save_and_keep_older(&themed("2")).unwrap();
    fs::write(folder.path(), "{").unwrap();
    // Stands for a full disk.
    fs::create_dir(folder.path().with_file_name("settings.json.damaged-1")).unwrap();
    let mut loaded = folder.load();
    assert!(matches!(loaded.problem, Some(Problem::Unreadable(_))));
    assert_eq!(
        loaded.content,
        themed("1"),
        "the older version is still shown"
    );
    assert!(loaded.file.save_and_keep_older(&themed("3")).is_err());
    assert_eq!(fs::read_to_string(folder.path()).unwrap(), "{");
}

#[test]
fn a_file_that_appears_after_the_start_is_kept() {
    let folder = Folder::new();
    let mut file = folder.load().file;
    let found = r#"{"version":1,"appearance":{"theme":"nord"}}"#;
    fs::write(folder.path(), found).unwrap_or_else(|_| {
        fs::create_dir_all(folder.path().parent().expect("a parent")).expect("a folder");
        fs::write(folder.path(), found).expect("a file");
    });
    for n in 1..=6 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    let copy = folder.path().with_file_name("settings.json.found-1");
    assert_eq!(fs::read_to_string(copy).unwrap(), found);
}

/// A virus scanner or a backup program holds a file so that nobody else can open it.
#[cfg(windows)]
#[test]
fn a_file_held_for_a_moment_does_not_stop_saving() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;

    let folder = Folder::new();
    let mut file = folder.load().file;
    for n in 1..=4 {
        file.save_and_keep_older(&themed(&n.to_string())).unwrap();
    }
    let hold = |name: &str| {
        let path = folder.path().with_file_name(name);
        fs::File::options()
            .read(true)
            .share_mode(0)
            .open(path)
            .expect("nobody else has it")
    };
    let held = hold("settings.json");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    file.save_and_keep_older(&themed("5")).unwrap();
    release.join().unwrap();
    assert_eq!(themes(&folder), ["5", "4", "3", "2"]);

    let held = hold("settings.json.older-3");
    let result = file.save_and_keep_older(&themed("6"));
    assert!(
        matches!(result, Err(SaveError::OlderNotKept(_))),
        "{result:?}"
    );
    drop(held);
    assert_eq!(themes(&folder), ["6", "4", "3", "2"]);

    // Others may read it, and nobody may replace it. Failed tries move no older version.
    let path = folder.path();
    let held = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .expect("a file");
    for _ in 0..3 {
        let result = file.save_and_keep_older(&themed("7"));
        assert!(matches!(result, Err(SaveError::Io(_))), "{result:?}");
    }
    drop(held);
    file.save_and_keep_older(&themed("7")).unwrap();
    assert_eq!(themes(&folder), ["7", "6", "4", "3"]);

    let held = hold("settings.json");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    let loaded = folder.load();
    release.join().unwrap();
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    assert_eq!(loaded.content, themed("7"));
}

#[test]
fn fonts_for_a_terminal_are_known_by_name() {
    use warsha_core::settings::may_be_monospace;
    for font in [
        "JetBrains Mono",
        "Consolas",
        "Courier New",
        "CaskaydiaCove NF",
        "FiraCode Nerd Font",
    ] {
        assert!(may_be_monospace(font), "{font}");
    }
    for font in [
        "Segoe UI",
        "Arial",
        "Info",
        "Geist",
        "Symbols Nerd Font Mono",
    ] {
        assert!(!may_be_monospace(font), "{font}");
    }
}

#[test]
fn fonts_go_around() {
    use warsha_core::settings::step_font;
    let fonts = ["A", "B", "C"].map(String::from);
    let step = |now, by| step_font(&fonts, now, by).expect("a font");
    assert_eq!(step("A", 1), "B");
    assert_eq!(step("C", 1), "A");
    assert_eq!(step("b", 1), "C");
    assert_eq!(step("A", -1), "C");
    assert_eq!(step("not there", -1), "A");
    assert_eq!(step_font(&[], "A", 1), None);
}
