//! The settings file: what a user, a crash or another version of the app can do to it.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;
use warsha_core::document::{Document, Loaded, Problem, load};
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
        names.sort();
        names
    }
}

#[test]
fn a_first_start_uses_the_defaults_of_govi() {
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
        ("paper", ChromeMode::Follow)
    );
    assert_eq!(
        (terminal.font.as_str(), terminal.font_size),
        ("JetBrains Mono", 14)
    );
    assert_eq!((terminal.line_height, terminal.padding), (8, 8));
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
        mut content, file, ..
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
        let loaded = folder.load();
        assert_eq!(loaded.content, Settings::default());
        let Some(Problem::Damaged { moved_to, reason }) = loaded.problem else {
            panic!("{damaged}: {:?}", loaded.problem);
        };
        assert!(!reason.is_empty());
        assert_eq!(fs::read_to_string(&moved_to).unwrap(), damaged);
        loaded.file.save(&loaded.content).unwrap();
        assert!(folder.load().problem.is_none());

        // A second accident does not replace the first copy.
        fs::write(folder.path(), "again").unwrap();
        folder.load();
        assert_eq!(fs::read_to_string(&moved_to).unwrap(), damaged);
        assert_eq!(
            folder.files(),
            ["settings.json.damaged-1", "settings.json.damaged-2"]
        );
    }
}

#[test]
fn a_newer_file_is_not_touched() {
    let newer = r#"{"version":2,"terminal":"something else"}"#;
    let folder = Folder::with(newer);
    let loaded = folder.load();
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
    let loaded = folder.load();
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
    let loaded = folder.load();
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
    let loaded = folder.load();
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
        let loaded: Loaded<Third> = load(folder.path());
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
