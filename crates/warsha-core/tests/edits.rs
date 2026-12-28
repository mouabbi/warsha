//! Settings that the app and a person change at the same time.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use warsha_core::document::load;
use warsha_core::edits::Edits;
use warsha_core::settings::Settings;

struct Setup {
    path: PathBuf,
    told: Arc<Mutex<Vec<String>>>,
    edits: Option<Edits<Settings>>,
    _folder: TempDir,
}

impl Setup {
    /// Starts with a file that has a large font.
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("settings.json");
        fs::write(&path, r#"{"version":1,"terminal":{"font_size":20}}"#).expect("a file");
        let loaded = load::<Settings>(&path);
        let told = Arc::new(Mutex::new(Vec::new()));
        let list = told.clone();
        let report = move |trouble| list.lock().expect("the list").push(trouble);
        let edits = Edits::new(loaded.content, loaded.file, report).expect("a thread");
        Self {
            path,
            told,
            edits: Some(edits),
            _folder: folder,
        }
    }

    fn choose(&self, theme: &'static str) {
        let edits = self.edits.as_ref().expect("not finished");
        edits.change(move |settings| settings.appearance.theme = theme.into());
    }

    /// Ends the thread, which saves first. Returns the messages for the user.
    fn finish(&mut self) -> Vec<String> {
        self.edits = None;
        std::mem::take(&mut *self.told.lock().expect("the list"))
    }

    fn saved(&self) -> (String, u8) {
        let loaded = load::<Settings>(&self.path);
        assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
        let settings = loaded.content;
        (settings.appearance.theme, settings.terminal.font_size)
    }
}

#[test]
fn the_last_choice_is_saved_before_the_end() {
    let mut setup = Setup::new();
    for theme in ["nord", "paper", "ember"] {
        setup.choose(theme);
    }
    assert!(setup.finish().is_empty());
    assert_eq!(setup.saved(), ("ember".into(), 20));
}

#[test]
fn values_changed_by_hand_stay() {
    let mut setup = Setup::new();
    let by_hand = r#"{"version":1,"terminal":{"font_size":24}}"#;
    fs::write(&setup.path, by_hand).unwrap();
    setup.choose("nord");
    assert!(setup.finish().is_empty());
    assert_eq!(setup.saved(), ("nord".into(), 24));
}

#[test]
fn a_mistake_by_hand_costs_no_setting_and_is_reported() {
    let mut setup = Setup::new();
    let mistake = r#"{"version":1,"terminal":{"font_size":24},}"#;
    fs::write(&setup.path, mistake).unwrap();
    setup.choose("nord");
    let told = setup.finish();
    assert_eq!(told.len(), 1, "{told:?}");
    let copy = setup.path.with_file_name("settings.json.damaged-1");
    assert!(told[0].contains(copy.to_str().unwrap()), "{told:?}");
    assert_eq!(fs::read_to_string(copy).unwrap(), mistake);
    assert_eq!(setup.saved(), ("nord".into(), 20));
}

#[test]
fn a_file_of_a_newer_app_stays_and_is_reported() {
    let mut setup = Setup::new();
    let newer = r#"{"version":99}"#;
    fs::write(&setup.path, newer).unwrap();
    setup.choose("nord");
    let told = setup.finish();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("could not be saved"), "{told:?}");
    assert_eq!(fs::read_to_string(&setup.path).unwrap(), newer);
}

#[test]
fn a_save_that_failed_is_tried_again() {
    let mut setup = Setup::new();
    // Stands for a full disk.
    let new = setup.path.with_file_name("settings.json.new");
    fs::create_dir(&new).unwrap();
    setup.choose("nord");
    let start = Instant::now();
    while setup.told.lock().unwrap().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "no message");
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_dir(&new).unwrap();
    // The change from before the error is still there.
    let told = setup.finish();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("keeps trying"), "{told:?}");
    assert_eq!(setup.saved(), ("nord".into(), 20));
}
